//! What a player rides, whichever mount it is (`common::mount`): it rides out
//! of combat, and anything but riding puts it on its feet, opening a glider
//! (`common_bevy::systems::movement::press`) and being thrown by a bouncer
//! (`movement::Afoot`) among the rest. The ride is `Status::mounted`, sent
//! whole to every client that sees the actor, so each moves and draws it as
//! its mount goes.

use bevy::prelude::*;

use common_bevy::{
    components::{resources::CombatState, status::Status, AirTime},
    message::{Component, Event, *},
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
        if status.mounted.is_some() {
            status.mounted = None;
            commands.write_message(Do { event: Event::Incremental { ent, component: Component::Status(*status) } });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use common::mount::Kind;
    use common_bevy::components::Air;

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

    /// A player gets on any mount on the ground and nowhere in the air, and
    /// off it in either; and from one onto another.
    #[test]
    fn a_mount_is_got_on_from_the_ground() {
        for (kind, other) in [(Kind::Horse, Kind::Skis), (Kind::Skis, Kind::Horse)] {
            assert_eq!(asked(Air::Grounded, None, Some(kind)), Some(kind));
            assert_eq!(asked(Air::Grounded, Some(other), Some(kind)), Some(kind));
            for air in [Air::Crouching { left: 50, pace: 40, rises: 250 }, Air::Rising(100), Air::Falling(-400), Air::Falling(300), Air::Gliding] {
                assert_eq!(asked(air, None, Some(kind)), None, "it got on in the air, {air:?}");
                assert_eq!(asked(air, Some(kind), None), None, "it did not get off in the air, {air:?}");
            }
        }
    }

    #[test]
    fn work_has_a_rider_off_any_mount() {
        for kind in [Kind::Horse, Kind::Skis] {
            let mut world = World::new();
            world.init_resource::<Messages<Do>>();
            let ent = world.spawn(Status { mounted: Some(kind), ..default() }).id();
            world.write_message(Do { event: Event::Activity { ent, activity: Some(common::gathering::Activity::Haul) } });
            world.run_system_once(dismount).unwrap();
            assert_eq!(world.get::<Status>(ent).unwrap().mounted, None, "{kind:?}");
        }
    }
}
