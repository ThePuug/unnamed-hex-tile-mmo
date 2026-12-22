//! Whether an actor is in combat: entered by a blow given or taken, left
//! once none has fallen for a while and no foe is near.

use std::time::Duration;

use bevy::prelude::*;
use common_bevy::{
    components::{behaviour::Side, resources::{CombatState, Health}, Loc},
    message::{Component, Do, Event},
    moment::Moment,
    plugins::nntree::NNTree,
};

use crate::behaviour::hostiles_near;

/// How near a foe keeps an actor in combat, in tiles: past every reach.
pub const COMBAT_EXIT_RADIUS: u32 = 30;

/// How long after its last blow an actor stays in combat, whoever is near
pub const COMBAT_EXIT_WAIT: Duration = Duration::from_secs(5);

/// Takes each actor out of combat [`COMBAT_EXIT_WAIT`] after its last blow,
/// once no living foe is within [`COMBAT_EXIT_RADIUS`] ([`hostiles_near`]).
pub fn update_combat_state(
    mut writer: MessageWriter<Do>,
    mut query: Query<(Entity, &Loc, &mut CombatState, Option<&Side>)>,
    others: Query<(&Side, &Health)>,
    nntree: Res<NNTree>,
    time: Res<Time>,
) {
    let now = Moment::ZERO + time.elapsed();
    for (ent, &loc, mut state, side) in &mut query {
        if !state.in_combat || now.since(state.last_action) < COMBAT_EXIT_WAIT {
            continue;
        }
        let lookup = |other| others.get(other).ok().map(|(side, health)| (*side, health.state));
        if side.is_some_and(|&side| hostiles_near(&nntree, ent, loc, COMBAT_EXIT_RADIUS, side, lookup).next().is_some()) {
            continue;
        }
        state.in_combat = false;
        writer.write(Do { event: Event::Incremental { ent, component: Component::CombatState(*state) } });
    }
}

/// Holds an actor in combat from now, for a blow it gave or took.
pub fn enter_combat(ent: Entity, state: &mut CombatState, time: &Time, writer: &mut MessageWriter<Do>) {
    state.last_action = Moment::ZERO + time.elapsed();
    if !state.in_combat {
        state.in_combat = true;
        writer.write(Do { event: Event::Incremental { ent, component: Component::CombatState(*state) } });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use common_bevy::plugins::nntree::{NNTreePlugin, NearestNeighbor};
    use qrz::Qrz;

    /// A foe keeps it in combat while it lives; one dead, one that is no
    /// fighter, and one of its own side do not.
    #[test]
    fn only_a_living_foe_keeps_an_actor_in_combat() {
        let left = |beside: &dyn Fn(&mut EntityWorldMut)| {
            let mut app = App::new();
            app.add_plugins(NNTreePlugin);
            app.add_message::<Do>();
            let mut time = Time::<()>::default();
            time.advance_by(COMBAT_EXIT_WAIT);
            app.insert_resource(time);
            let at = |q: i32| Loc::new(Qrz { q, r: 0, z: 1 });
            let struck = app.world_mut().spawn((at(0), Side::WILD, Health::full(10.0), CombatState { in_combat: true, last_action: Moment::ZERO })).id();
            let mut other = app.world_mut().spawn(at(3));
            other.insert(NearestNeighbor::new(other.id(), at(3)));
            beside(&mut other);
            app.world_mut().run_system_once(update_combat_state).unwrap();
            !app.world().get::<CombatState>(struck).unwrap().in_combat
        };
        assert!(!left(&|foe| { foe.insert((Side::PLAYERS, Health::full(10.0))); }), "a foe in sight");
        assert!(left(&|dead| { dead.insert((Side::PLAYERS, Health { state: 0.0, max: 10.0 })); }), "a foe down");
        assert!(left(&|settler| { settler.insert(Side::PLAYERS); }), "one that is no fighter");
        assert!(left(&|friend| { friend.insert((Side::WILD, Health::full(10.0))); }), "one of its own");
    }
}
