use bevy::prelude::Entity;
use common_bevy::{
    components::{status::Status, tiles},
    message::AbilityType,
    systems::targeting,
    tuning::Tuning,
};

use super::{Abilities, Blow, Cast};
use crate::leap::{away, slide, LEAP_MS};

/// A skill that is a blow that leaves bleeds: a light strike on a target
/// within the caster's reach, and on everyone hostile on that target's hex
/// (`Abilities::on_hex`), each left with stacks of bleed
/// (`Abilities::attack`). The blow is as its user's Force and its strength
/// have it; a stack ticks for what every stack does, stronger as the
/// skill is, and a skill says only how many it leaves and for how long,
/// longer by its user's Grasp. One to each Approach, each leaving more on
/// a foe that Approach catches ([`deep`]):
///
/// - Rend: the most, on any foe.
/// - Shiv: more from past its target's forward faces.
/// - Skewer: more on a target mid-activation.
/// - Reprisal: more on the foe that last hurt its user, within
///   `Tuning::reprisal_secs`.
/// - Maul: more on a foe held, rooted or slowed.
/// - Graze: its user springs `Tuning::graze_tiles` clear as it lands, over
///   the ground and inside its leash.
pub fn strike(abilities: &mut Abilities, cast: &Cast) {
    let tuning = *abilities.tuning;
    let Ok((target, target_loc)) = cast.struck() else { return };
    let potency = cast.attrs.base_potency(&tuning) * cast.strength;
    for struck in abilities.on_hex(cast, target) {
        let blow = Blow {
            damage: potency * cast.attrs.force(&tuning) * tuning.damage(cast.ability),
            bleeds: stacks(&tuning, cast.ability, deep(abilities, cast, struck)),
            bleed_tick: potency * tuning.bleed_tick,
            bleed_secs: tuning.bleeds(cast.ability).1,
            ..Blow::default()
        };
        abilities.attack(cast.ent, struck, cast.ability, blow);
    }
    if cast.ability == AbilityType::Graze {
        let leash = abilities.leash(cast.ent);
        if let Some(landing) = away(&abilities.map, *cast.loc, *target_loc, tiles(tuning.graze_tiles), leash) {
            slide(cast.ent, landing, LEAP_MS, None, &mut abilities.commands, &mut abilities.writer);
        }
    }
}

/// The stacks of bleed `ability` leaves, the same in every build: its own
/// (`Tuning::bleeds`), and what catching its foe as its Approach does adds
/// where it is `deep`.
pub fn stacks(tuning: &Tuning, ability: AbilityType, deep: bool) -> u32 {
    let deeper = match ability {
        AbilityType::Shiv => tuning.shiv_flank,
        AbilityType::Skewer => tuning.skewer_caught,
        AbilityType::Reprisal => tuning.reprisal_answer,
        AbilityType::Maul => tuning.maul_bound,
        _ => 0.0,
    };
    (tuning.bleeds(ability).0 + if deep { deeper } else { 0.0 }).round().max(0.0) as u32
}

/// Whether `cast`'s wound lands deep on `struck`, by its skill's own rule
fn deep(abilities: &Abilities, cast: &Cast, struck: Entity) -> bool {
    let tuning = *abilities.tuning;
    match cast.ability {
        AbilityType::Shiv => abilities.actors.get(struck).is_ok_and(|(at, _, heading, ..)| targeting::flanked(heading, at, &cast.loc)),
        AbilityType::Skewer => abilities.activation_of(struck).is_some(),
        AbilityType::Reprisal => abilities.hurts.get(cast.ent).is_ok_and(|hurt| hurt.answers(struck, abilities.game_now(), tuning.reprisal_secs)),
        AbilityType::Maul => abilities.statuses.get(struck).is_ok_and(bound),
        _ => false,
    }
}

/// Whether an actor with `status` is held, rooted or slowed now
pub fn bound(status: &Status) -> bool {
    status.is_held() || status.is_slowed()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_skill_leaves_more_bleeds_where_its_approach_catches_its_foe() {
        let tuning = Tuning::DEFAULT;
        for ability in [AbilityType::Shiv, AbilityType::Skewer, AbilityType::Reprisal, AbilityType::Maul] {
            assert!(stacks(&tuning, ability, true) > stacks(&tuning, ability, false), "{ability:?}");
        }
        for ability in [AbilityType::Rend, AbilityType::Graze] {
            assert_eq!(stacks(&tuning, ability, true), stacks(&tuning, ability, false), "{ability:?} leaves as many on any foe");
        }
    }
}
