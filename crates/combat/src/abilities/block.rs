use common_bevy::{components::status::Block, message::AbilityType};

use super::{Abilities, Cast};
use crate::landing;

/// A skill that blocks: for `Tuning::block_secs` the next attack on its
/// user, a strike or an auto-attack, is stopped whole (`Status::stop`,
/// `Abilities::attack`).
///
/// - Clash: its striker is stunned `Tuning::clash_stun` seconds, longer by
///   its user's Grasp (`Abilities::attack`).
/// - Counter: its striker is struck at once for `Tuning::counter_reflect`
///   of the blow, as strong as it was taken (`Cast::strength`).
pub fn take(abilities: &mut Abilities, cast: &Cast) {
    let tuning = *abilities.tuning;
    let power = match cast.ability {
        AbilityType::Clash => tuning.clash_stun,
        AbilityType::Counter => tuning.counter_reflect * cast.strength,
        _ => 0.0,
    };
    let block = Block { ability: cast.ability, attacks: 1, remaining: tuning.block_secs, power };
    landing::update(cast.ent, &mut abilities.statuses, &mut abilities.commands, &mut abilities.writer, |status| {
        status.block = Some(block);
    });
}
