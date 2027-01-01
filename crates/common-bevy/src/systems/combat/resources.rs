use bevy::prelude::*;
use crate::{
    components::{ActorAttributes, Loc, position::Position, resources::*},
    message::{Component as MessageComponent, Event, *},
    moment::Moment,
};
use crate::{settings::{Setting, Settings}, tuning::Tuning};

/// What every actor is spawned fighting with, all of it from its
/// attributes: its pools full, out of combat, no target, and loaded by
/// no one. A player and
/// an NPC are both spawned with it, so what one starts with the other does.
#[derive(Bundle)]
pub struct Fighter {
    pub attrs: ActorAttributes,
    pub health: Health,
    pub endurance: Endurance,
    pub combat_state: CombatState,
    pub target: crate::components::target::Target,
}

impl Fighter {
    /// An actor with `attrs`, spawned at `now`
    pub fn new(tuning: &Tuning, attrs: ActorAttributes, now: Moment) -> Self {
        Self {
            attrs,
            health: Health::full(attrs.max_health(tuning)),
            endurance: Endurance::full(attrs.max_endurance(tuning)),
            combat_state: CombatState { in_combat: false, last_action: now },
            target: default(),
        }
    }
}

/// Health an NPC walking home regains each second: a leash reset, not a
/// regen (`Status::returning`)
pub const RETURNING_HEALTH_REGEN: f32 = 100.0;

/// Health an actor in combat regains each second: none
pub const COMBAT_HEALTH_REGEN: f32 = 0.0;

/// Has every guard gather over the tick it runs on, the server's and each
/// client's alike (`Guard::gather`), so one is sent only as it is drained.
pub fn gather_guard(tuning: Res<Tuning>, mut guards: Query<&mut Guard>, time: Res<Time>) {
    for mut guard in &mut guards {
        if guard.state < guard.max {
            guard.gather(tuning.guard_regen, time.delta_secs());
        }
    }
}

/// Regenerates every actor's endurance and health over the tick it runs on.
/// Endurance regenerates steadily, in combat or out, as fast for a deep
/// pool as for a shallow one, and faster by what its actor wears for it
/// (`ActorAttributes::recovery`).
/// Health regenerates at `RETURNING_HEALTH_REGEN` a second on the way
/// home, else `Setting::RestingHealth` out of combat and
/// `COMBAT_HEALTH_REGEN` in it.
pub fn regenerate_resources(
    tuning: Res<Tuning>,
    settings: Res<Settings>,
    mut query: Query<(&mut Health, Option<&mut Endurance>, &CombatState, Option<&crate::components::status::Status>, Option<&ActorAttributes>)>,
    time: Res<Time>,
) {
    let dt = time.delta_secs();

    for (mut health, endurance, combat_state, status, attrs) in &mut query {
        // The dead regenerate nothing, in combat or out
        if health.state <= 0.0 {
            continue;
        }

        if let Some(mut endurance) = endurance.filter(|endurance| endurance.state < endurance.max) {
            let regained = tuning.endurance_regen * tuning.endurance_pool * attrs.map_or(1.0, |attrs| attrs.recovery(&tuning)) * dt;
            endurance.state = (endurance.state + regained).min(endurance.max);
        }

        let health_regen_rate = if status.is_some_and(|status| status.returning) {
            RETURNING_HEALTH_REGEN
        } else if !combat_state.in_combat {
            settings.get(Setting::RestingHealth) as f32
        } else {
            COMBAT_HEALTH_REGEN
        };

        if health_regen_rate > 0.0 {
            health.state = (health.state + health_regen_rate * dt).min(health.max);
        }
    }
}

/// Where a player who died stands again: at its `home`, or at
/// `spawn_point` where it has none.
pub fn stands_again(spawn_point: &SpawnPoint, home: Option<&crate::components::Home>, map: Option<&crate::resources::map::Map>) -> qrz::Qrz {
    home.map_or(spawn_point.0, |home| map.and_then(|map| beside(map, home.0)).unwrap_or(home.0))
}

/// Where an actor at home on `home` stands: there, or on the first tile
/// round it a walker may enter where what stands on `home` fills it. None
/// where the map does not hold `home` or no tile round it is open.
fn beside(map: &crate::resources::map::Map, home: qrz::Qrz) -> Option<qrz::Qrz> {
    use crate::systems::movement::is_full;
    let floor = map.stood(home)?;
    if !is_full(map, floor) {
        return Some(home);
    }
    map.neighbors(floor).into_iter().map(|(tile, _)| tile).find(|tile| !is_full(map, *tile)).map(|tile| tile + qrz::Qrz::Z)
}

/// Despawns every actor at no health for the clients, once: a player's body
/// stays with a `RespawnTimer`, an NPC's goes (`actor::cleanup_despawned`
/// of combat), and its effects end with it (`Status::ended`), as does what held
/// it off the ground (`Air::let_go`). The server's.
pub fn check_death(
    mut commands: Commands,
    mut writer: MessageWriter<Do>,
    time: Res<Time>,
    mut query: Query<(Entity, Has<crate::components::behaviour::PlayerControlled>, &mut Health, Option<&mut crate::components::status::Status>, Option<&mut crate::components::AirTime>), Without<RespawnTimer>>,
) {
    for (ent, is_player, mut health, status, air) in &mut query {
        if health.state <= 0.0 {
            health.state = 0.0;
            if let Some(mut status) = status {
                *status = status.ended();
            }
            if let Some(mut air) = air {
                air.state = air.state.let_go();
            }

            if is_player {
                commands.entity(ent).insert(RespawnTimer::new(Moment::ZERO + time.elapsed()));
            }

            // Despawned at once, a player and an NPC alike
            writer.write(Do {
                event: Event::Despawn { ent, died: true },
            });
        }
    }
}

/// Stands every player dead for `Setting::RespawnWait` at its `Home`, or
/// at the `SpawnPoint` where it has none, its pools full, once the server
/// has read the ground there; beside its home, where that is a hearth
/// filling its tile
/// Runs on server only
pub fn process_respawn(
    mut commands: Commands,
    mut writer: MessageWriter<Do>,
    time: Res<Time>,
    settings: Res<Settings>,
    spawn_point: Option<Res<SpawnPoint>>,
    map: Option<Res<crate::resources::map::Map>>,
    mut query: Query<(Entity, &RespawnTimer, &mut Health, Option<&mut Endurance>, &mut Loc, &mut Position, Option<&crate::components::behaviour::PlayerControlled>, Option<&crate::components::Home>)>,
) {
    let Some(spawn_point) = spawn_point else { return };
    for (ent, timer, mut health, endurance, mut loc, mut position, player_controlled, home) in &mut query {
        if timer.should_respawn(Moment::ZERO + time.elapsed(), settings.lasts(Setting::RespawnWait)) {
            let spawn_qrz = stands_again(&spawn_point, home, map.as_deref());
            *loc = Loc::new(spawn_qrz);
            *position = Position::at_tile(spawn_qrz);
            health.state = health.max;
            commands.entity(ent).remove::<RespawnTimer>();

            // The tile is broadcast as any change of `Loc` is: the chunk
            // stream follows that, never the `Respawn`
            writer.write(Do { event: Event::Incremental { ent, component: MessageComponent::Loc(*loc) } });

            // Clients stand it again at the spawn point, before its pools
            // say it is alive
            writer.write(Do { event: Event::Respawn { ent, qrz: spawn_qrz } });

            writer.write(Do {
                event: Event::Incremental {
                    ent,
                    component: MessageComponent::Health(*health),
                },
            });
            if let Some(mut endurance) = endurance {
                endurance.state = endurance.max;
                writer.write(Do { event: Event::Incremental { ent, component: MessageComponent::Endurance(*endurance) } });
            }

            // Its own side targets it as an ally by this
            if let Some(pc) = player_controlled {
                writer.write(Do {
                    event: Event::Incremental {
                        ent,
                        component: MessageComponent::PlayerControlled(*pc),
                    },
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Helper to create test attributes with simple values
    // Axes: might/agility (negative/positive), physique/discipline (negative/positive)
    fn test_attrs_simple(
        might_agility_axis: i8,     // Negative for might, positive for agility
        physique_discipline_axis: i8,  // Negative for physique, positive for discipline
    ) -> ActorAttributes {
        ActorAttributes::new(
            might_agility_axis, 0, 0,      // might_agility: axis, spectrum, shift
            physique_discipline_axis, 0, 0,   // physique_discipline: axis, spectrum, shift
            0, 0, 0,                      // instinct_resolve: axis, spectrum, shift
        )
    }

    // ===== INVARIANT TESTS =====
    // These tests verify critical architectural invariants

    #[test]
    fn the_dead_regenerate_nothing() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        let mut time = Time::<()>::default();
        time.advance_by(std::time::Duration::from_secs(1));
        world.insert_resource(time);
        world.init_resource::<Tuning>();
        world.init_resource::<Settings>();
        let body = world.spawn((
            Health { state: 0.0, max: 100.0 },
            CombatState { in_combat: false, last_action: Moment::ZERO },
        )).id();

        world.run_system_once(regenerate_resources).unwrap();

        assert_eq!(world.get::<Health>(body).unwrap().state, 0.0, "out of combat, still dead");
    }

    #[test]
    fn endurance_comes_back_in_combat_as_out() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        let mut time = Time::<()>::default();
        time.advance_by(std::time::Duration::from_secs(1));
        world.insert_resource(time);
        world.init_resource::<Tuning>();
        world.init_resource::<Settings>();
        let pools = |in_combat: bool| (
            Health { state: 100.0, max: 100.0 },
            Endurance { state: 10.0, max: 100.0 },
            CombatState { in_combat, last_action: Moment::ZERO },
        );
        let fighting = world.spawn(pools(true)).id();
        let resting = world.spawn(pools(false)).id();

        world.run_system_once(regenerate_resources).unwrap();

        assert!(world.get::<Endurance>(fighting).unwrap().state > 10.0, "in combat, it comes back");
        assert_eq!(world.get::<Endurance>(fighting).unwrap().state, world.get::<Endurance>(resting).unwrap().state, "as fast as out of it");
    }

    #[test]
    fn an_actor_is_spawned_with_its_pools_full() {
        let tuning = Tuning::DEFAULT;
        let now = Moment::from_millis(3_000);
        let attrs = test_attrs_simple(0, -5);
        let fighter = Fighter::new(&tuning, attrs, now);
        assert_eq!((fighter.health.state, fighter.health.max), (attrs.max_health(&tuning), attrs.max_health(&tuning)));
        assert_eq!((fighter.endurance.state, fighter.endurance.max), (attrs.max_endurance(&tuning), attrs.max_endurance(&tuning)));
        assert!(!fighter.combat_state.in_combat);
        assert_eq!(fighter.combat_state.last_action, now);
    }

    // ===== SYSTEM TESTS =====

    /// A body at no health is despawned once: a respawn timer already
    /// running marks a death already handled, and a living body is left
    /// alone.
    #[test]
    fn the_dead_are_despawned_once() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        world.init_resource::<Time>();
        world.init_resource::<Messages<Do>>();
        let dead = world.spawn(Health { state: 0.0, max: 100.0 }).id();
        world.spawn((Health { state: 0.0, max: 100.0 }, RespawnTimer::new(Moment::ZERO)));
        world.spawn(Health { state: 50.0, max: 100.0 });

        world.run_system_once(check_death).unwrap();

        let despawned: Vec<Entity> = world
            .resource::<Messages<Do>>()
            .iter_current_update_messages()
            .filter_map(|message| match message.event {
                Event::Despawn { ent, died: true } => Some(ent),
                _ => None,
            })
            .collect();
        assert_eq!(despawned, vec![dead]);
    }
}
