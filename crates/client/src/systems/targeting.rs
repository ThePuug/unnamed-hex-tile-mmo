//! The hostile and the ally each actor has targeted, picked for all of them
//! every frame: whatever shows a target reads it and picks none.

use bevy::prelude::*;

use common_bevy::{
    components::{
        ally_target::AllyTarget,
        behaviour::Side,
        heading::Heading,
        target::{Selection, Target},
        Actor, Loc,
    },
    plugins::nntree::NNTree,
    systems::{bodies::Held, targeting::update_targets_impl},
};

use crate::{components::DeathMarker, systems::lock::Lock};

/// Selects every actor's hostile `Target` each frame, so a target that
/// moves out of reach or arc is dropped at once, not only when the actor
/// itself turns or moves. The player's is the foe it has locked, while it has
/// one (`lock::Lock`). The dead target no one, and no one targets them.
pub fn update_targets(
    mut query: Query<(Entity, &Loc, &Heading, &mut Target, Has<Actor>)>,
    sides: Query<&Side, Without<DeathMarker>>,
    nntree: Res<NNTree>,
    held: Res<Held>,
    lock: Res<Lock>,
) {
    for (ent, loc, heading, mut target, player) in &mut query {
        if let Some(foe) = lock.foe.filter(|_| player) {
            target.select(Some(foe));
            continue;
        }
        update_targets_impl(
            ent,
            *loc,
            *heading,
            &mut *target,
            &nntree,
            |e| sides.get(e).ok().copied(),
            Side::is_hostile_to,
            |whose, at| sides.get(ent).is_ok_and(|&side| held.hider(*loc, at, side, whose).is_some()),
        );
    }
}

/// Selects every actor's `AllyTarget` each frame as `update_targets` does
/// its hostile one, wanting the actors on its own side. UI systems read
/// the component and never select for themselves.
pub fn update_ally_targets(
    mut query: Query<(Entity, &Loc, &Heading, &mut AllyTarget)>,
    sides: Query<&Side, Without<DeathMarker>>,
    nntree: Res<NNTree>,
) {
    for (ent, loc, heading, mut ally_target) in &mut query {
        update_targets_impl(
            ent,
            *loc,
            *heading,
            &mut *ally_target,
            &nntree,
            |e| sides.get(e).ok().copied(),
            |own, side| side == own,
            // No body hides one of its own side from another
            |_, _| false,
        );
    }
}
