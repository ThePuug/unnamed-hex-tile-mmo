use common_bevy::{components::tiles, message::Outcome};

use super::{Abilities, Cast};

/// Yank, a defence: drags its target, a living hostile within its range
/// and its user's arc as its activation ends (`AbilityType::reach`),
/// `Tuning::yank_tiles` toward its user, ending what the target was
/// activating (`Abilities::drag`), and leaving it slowed to
/// `Tuning::yank_slow` of its pace for `Tuning::yank_slow_secs`, which its
/// user's Grasp lengthens. No attack, so nothing blocks it.
pub fn pull(abilities: &mut Abilities, cast: &Cast) {
    let tuning = *abilities.tuning;
    let Ok((target, _)) = cast.struck() else { return };
    let tiles = tiles(tuning.yank_tiles).min(i8::MAX as usize) as i8;
    abilities.told(cast.ent, cast.ability, Some(target), 0.0, Outcome::Landed);
    abilities.drag(target, cast.loc, tiles);
    abilities.slow(target, tuning.yank_slow, tuning.yank_slow_secs * cast.attrs.grasp(&tuning));
}
