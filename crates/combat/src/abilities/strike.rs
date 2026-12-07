use common_bevy::{components::tiles, message::AbilityType, tuning::Tuning};

use super::{Abilities, Blow, Cast};

/// A skill that is one strike on a target within the caster's reach, and
/// on everyone hostile on that target's hex (`Abilities::on_hex`), for
/// its [`share`] of base potency as its user's Force and its strength
/// have it (`Cast::strength`), with what is its own:
///
/// - Frenzy: quick to return.
/// - Overpower: one heavy blow, slow to land.
/// - Backstab: a heavy blow that lands only from past its target's forward
///   faces (`Abilities::resolve`).
/// - Kick: knocks its target back as it lands, `Tuning::kick_tiles` along
///   the line from the caster, over the ground and inside the target's
///   leash (`Abilities::drag`).
/// - Punish: harder on a target mid-activation.
/// - Defy: harder the more of its user's health is lost.
/// - Lunge: one heavy blow, quick to land and long to come ready.
pub fn strike(abilities: &mut Abilities, cast: &Cast) {
    let tuning = *abilities.tuning;
    let Ok((target, _)) = cast.struck() else { return };
    let lost = abilities.health.get(cast.ent).map_or(0.0, |health| 1.0 - health.state / health.max.max(f32::EPSILON));
    let drag = match cast.ability {
        AbilityType::Kick => -(tiles(tuning.kick_tiles).min(i8::MAX as usize) as i8),
        _ => 0,
    };
    let potency = cast.attrs.base_potency(&tuning) * cast.attrs.force(&tuning) * cast.strength;
    for struck in abilities.on_hex(cast, target) {
        let caught = abilities.activation_of(struck).is_some();
        let blow = Blow {
            damage: potency * share(&tuning, cast.ability, caught, lost),
            drag,
            ..Blow::default()
        };
        abilities.attack(cast.ent, struck, cast.ability, blow);
    }
}

/// The share of base potency a strike of `ability` lands for, the same in
/// every build: its own share (`Tuning::damage`). A Punish strikes
/// `Tuning::punish_base` and `Tuning::punish_caught` more on a target
/// `caught` mid-activation; a Defy `Tuning::defy_damage` and up to
/// `Tuning::defy_low` more by the share of its user's health `lost`.
pub fn share(tuning: &Tuning, ability: AbilityType, caught: bool, lost: f32) -> f32 {
    match ability {
        AbilityType::Punish => tuning.punish_base + if caught { tuning.punish_caught } else { 0.0 },
        AbilityType::Defy => tuning.defy_damage + tuning.defy_low * lost.clamp(0.0, 1.0),
        ability => tuning.damage(ability),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_punish_strikes_harder_on_a_target_caught_mid_activation() {
        let tuning = Tuning::DEFAULT;
        assert!(share(&tuning, AbilityType::Punish, true, 0.0) > share(&tuning, AbilityType::Punish, false, 0.0));
    }

    #[test]
    fn a_defy_strikes_harder_the_more_health_its_user_has_lost() {
        let tuning = Tuning::DEFAULT;
        let defy = |lost| share(&tuning, AbilityType::Defy, false, lost);
        assert!(defy(0.5) > defy(0.0) && defy(1.0) > defy(0.5), "more for more lost");
    }
}
