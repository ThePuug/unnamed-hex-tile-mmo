//! The hostile and the ally each actor has targeted, picked for all of them
//! every frame: whatever shows a target reads it and picks none.

use bevy::prelude::*;

use common_bevy::{
    components::{
        ally_target::AllyTarget,
        behaviour::Side,
        heading::Heading,
        Loc,
        target::Target,
    },
    plugins::nntree::NNTree,
    systems::targeting::update_targets_impl,
};

/// Selects every actor's hostile `Target` each frame, so a target that
/// moves out of reach or arc is dropped at once, not only when the actor
/// itself turns or moves.
pub fn update_targets(
    mut query: Query<(Entity, &Loc, &Heading, &mut Target)>,
    sides: Query<&Side>,
    nntree: Res<NNTree>,
) {
    for (ent, loc, heading, mut target) in &mut query {
        update_targets_impl(
            ent,
            *loc,
            *heading,
            &mut *target,
            &nntree,
            |e| sides.get(e).ok().copied(),
            Side::is_hostile_to,
        );
    }
}

/// Selects every actor's `AllyTarget` each frame as `update_targets` does
/// its hostile one, wanting the actors on its own side. UI systems read
/// the component and never select for themselves.
pub fn update_ally_targets(
    mut query: Query<(Entity, &Loc, &Heading, &mut AllyTarget)>,
    sides: Query<&Side>,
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
        );
    }
}
