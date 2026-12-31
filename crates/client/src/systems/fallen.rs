//! A body that has fallen ([`DeathMarker`]): it is in the world to be seen
//! and in nothing else. As it falls it holds itself up no more and leaves the
//! fight; the physics brings it down as it does anyone, and `animator` plays
//! its `death` and holds the end of that. It lies a while, sinks into the
//! ground and is gone, but the one the client sees as, which lies until its
//! view ends or the server stands it again. What has no `death` to play, a
//! rune or a body whose file holds none, is gone at once.

use bevy::prelude::*;
use common_bevy::components::{
    activation::Activating, Actor, AirTime, Loc, position::{Position, VisualPosition},
    resources::{CombatState, Health}, status::Status,
};
use common_bevy::message::{Do, Event};
use common_bevy::moment::Moment;
use crate::{components::{Animates, DeathMarker, RemoteMotion, Viewed}, systems::animator::{Clip, Clips}};

/// How long a body lies from its fall before it sinks, and how long it takes
/// to be gone, in seconds.
const LIES: f32 = 3.5;
const SINKS: f32 = 1.5;
/// How deep it goes, in world units: under any body as it lies.
const DEEP: f32 = 1.8;

/// How far into the ground a body `fallen` for so many seconds has sunk.
fn sunk(fallen: f32) -> f32 {
    DEEP * ((fallen - LIES) / SINKS).clamp(0.0, 1.0).powi(2)
}

/// How far into the ground the body `marker` is on is drawn at `now`: none of
/// it for the one the client sees as.
pub fn depth(marker: &DeathMarker, viewed: bool, now: Moment) -> f32 {
    if viewed { 0.0 } else { sunk(now.since(marker.death_time).as_secs_f32()) }
}

/// A body [`respawn`] hid until it is alive again. Only these are shown
/// by [`show`]: a living actor hidden for any other reason stays hidden.
#[derive(Component)]
pub struct Respawning;

/// Has each body that falls let go of all it was doing: the skill it was
/// activating, the fight, every status, the way it went, and its glider or the
/// jump it was winding up (`Air::let_go`). The server does the same.
#[allow(clippy::type_complexity)]
pub fn fall(
    mut fallen: Query<
        (Option<&mut Activating>, Option<&mut CombatState>, Option<&mut Status>, Option<&mut RemoteMotion>, Option<&mut AirTime>),
        Added<DeathMarker>,
    >,
) {
    for (activating, combat, status, motion, air) in &mut fallen {
        if let Some(mut activating) = activating {
            activating.0 = None;
        }
        if let Some(mut combat) = combat {
            combat.in_combat = false;
        }
        if let Some(mut status) = status {
            *status = status.ended();
        }
        if let Some(mut motion) = motion {
            (motion.course, motion.told) = (None, None);
        }
        if let Some(mut air) = air {
            *air = AirTime { state: air.state.let_go(), step: air.step.let_go() };
        }
    }
}

/// Takes each body away once it has sunk, or, with no `death` to play, the
/// frame after it fell, when what struck it has been told over it.
pub fn go(
    mut commands: Commands,
    bodies: Query<(Entity, &DeathMarker, Option<&Animates>), Without<Viewed>>,
    clips: Query<&Clips>,
    time: Res<Time>,
) {
    for (body, marker, animates) in &bodies {
        let fallen = (Moment::ZERO + time.elapsed()).since(marker.death_time).as_secs_f32();
        let lies = animates.and_then(|animates| clips.get(animates.0).ok()).is_some_and(|clips| clips.node(Clip::Death).is_some());
        if fallen > if lies { LIES + SINKS } else { 0.0 } {
            commands.entity(body).despawn();
        }
    }
}

/// Stands a body the client kept, the local player's, again where the
/// server respawned it: hidden, it moves there and stands, and [`show`] shows
/// it once its health says it is alive. It never stands where it fell.
pub fn respawn(
    mut commands: Commands,
    mut reader: MessageReader<Do>,
    mut bodies: Query<&mut Transform, With<DeathMarker>>,
    map: Res<common_bevy::resources::map::Map>,
    origin: Res<crate::resources::RenderOrigin>,
) {
    for message in reader.read() {
        let Do { event: Event::Respawn { ent, qrz } } = message else { continue };
        let Ok(mut transform) = bodies.get_mut(*ent) else { continue };
        let at = origin.render_tile(&map, *qrz);
        transform.translation = at;
        commands.entity(*ent)
            .remove::<DeathMarker>()
            .insert((Visibility::Hidden, Respawning, Loc::new(*qrz), Position::at_tile(*qrz), VisualPosition::at(at)));
    }
}

/// Shows an actor hidden by its respawn ([`respawn`]) once it is alive
pub fn show(
    mut commands: Commands,
    mut query: Query<(Entity, &Health, &mut Visibility), (With<Actor>, With<Respawning>, Without<DeathMarker>)>,
) {
    for (ent, health, mut visibility) in &mut query {
        if health.state > 0.0 {
            *visibility = Visibility::Visible;
            commands.entity(ent).remove::<Respawning>();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use common_bevy::components::{heading::Course, Air};

    #[test]
    fn a_living_actor_hidden_by_anything_but_its_respawn_stays_hidden() {
        let mut world = World::new();
        let hidden = world.spawn((
            Actor,
            Health { max: 100.0, state: 100.0 },
            Visibility::Hidden,
        )).id();

        world.run_system_once(show).unwrap();

        assert_eq!(*world.get::<Visibility>(hidden).unwrap(), Visibility::Hidden);
    }

    /// A body lies, sinks and is gone; the one viewed lies on; and what has no
    /// `death` is there for the frame it fell in and no longer.
    #[test]
    fn a_body_is_gone_once_it_has_sunk_but_the_one_viewed() {
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        let fell = || DeathMarker { death_time: Moment::ZERO };
        let rig = world.spawn(Clips::holding(&[Clip::Idle, Clip::Death])).id();
        let bare = world.spawn(Clips::holding(&[Clip::Idle])).id();
        let viewed = world.spawn((fell(), Animates(rig), Viewed)).id();
        let other = world.spawn((fell(), Animates(rig))).id();
        let without = [world.spawn((fell(), Animates(bare))).id(), world.spawn(fell()).id()];
        let mut after = |secs: f32| {
            world.resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(secs));
            world.run_system_once(go).unwrap();
            [viewed, other, without[0], without[1]].map(|body| world.get_entity(body).is_ok())
        };

        assert_eq!(after(0.0), [true; 4], "all there as they fall");
        assert_eq!(after(0.01), [true, true, false, false], "with no death to play, gone");
        assert_eq!(after(LIES), [true, true, false, false]);
        assert_eq!(after(SINKS), [true, false, false, false], "the viewed one is kept");
        assert_eq!((sunk(LIES), sunk(LIES + SINKS)), (0.0, DEEP));
    }

    #[test]
    fn the_player_stands_again_only_where_it_respawns_and_shows_once_alive() {
        use qrz::Qrz;
        let mut app = App::new();
        app.add_message::<Do>();
        app.init_resource::<Time>();
        app.insert_resource(crate::resources::world_map());
        app.init_resource::<crate::resources::RenderOrigin>();
        app.add_systems(Update, (fall, go, respawn, show));
        let fell = DeathMarker { death_time: Moment::ZERO };
        let mounted = Status { mounted: Some(common::mount::Kind::Horse), ..default() };
        let player = app.world_mut().spawn((
            Actor, fell, Transform::default(), Visibility::Visible, Viewed,
            Health { max: 100.0, state: 100.0 }, mounted, Loc::new(Qrz { q: 9, r: 9, z: 0 }),
        )).id();
        app.update();
        assert!(app.world().get::<DeathMarker>(player).is_some(), "whole health alone leaves it lying where it fell");
        assert_eq!(app.world().get::<Status>(player), Some(&Status::default()), "its status gone with its death");
        assert_eq!(*app.world().get::<Visibility>(player).unwrap(), Visibility::Visible, "seen where it lies");

        let spawn_point = Qrz { q: 0, r: 0, z: 0 };
        app.world_mut().get_mut::<Health>(player).unwrap().state = 0.0;
        app.world_mut().write_message(Do { event: Event::Respawn { ent: player, qrz: spawn_point } });
        app.update();
        assert!(app.world().get::<DeathMarker>(player).is_none(), "respawned, it stands");
        assert_eq!(**app.world().get::<Loc>(player).unwrap(), spawn_point, "at the spawn point");
        assert_eq!(*app.world().get::<Visibility>(player).unwrap(), Visibility::Hidden, "unseen until it is alive");

        app.world_mut().get_mut::<Health>(player).unwrap().state = 100.0;
        app.update();
        assert_eq!(*app.world().get::<Visibility>(player).unwrap(), Visibility::Visible);
    }

    /// One struck down as it glided somewhere, a skill part way through, goes
    /// nowhere but down and does nothing more.
    #[test]
    fn a_body_lets_go_of_all_it_was_doing_as_it_falls() {
        use common_bevy::{components::activation::Activation, message::AbilityType};
        let mut world = World::new();
        let under_way = Activation { ability: AbilityType::Overpower, target: None, began: Moment::ZERO, length: std::time::Duration::from_secs(2) };
        let body = world.spawn((
            DeathMarker { death_time: Moment::ZERO },
            Activating(Some(under_way)),
            CombatState { in_combat: true, last_action: Moment::ZERO },
            RemoteMotion { course: Some(Course::AHEAD), ..default() },
            AirTime { state: Air::Gliding, step: Air::Gliding },
        )).id();

        world.run_system_once(fall).unwrap();

        assert!(!world.get::<CombatState>(body).unwrap().in_combat, "out of combat");
        assert!(world.get::<Activating>(body).unwrap().0.is_none(), "activating nothing");
        assert!(world.get::<RemoteMotion>(body).unwrap().course.is_none(), "going nowhere");
        assert_eq!(world.get::<AirTime>(body).unwrap().state, Air::Falling(0), "under no glider");
    }
}
