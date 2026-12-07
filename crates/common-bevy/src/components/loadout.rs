//! A player's bar: the skills it holds on its eight keys, any skill on any
//! key, none twice, as many as its Repertoire carries
//! (`ActorAttributes::repertoire`): every skill has a load
//! (`Tuning::load`), a stronger one a heavier, and a bar holds what fits.
//! The server holds it and uses no skill of a player's that is not on it;
//! the player changes it out of combat (`Event::SetLoadout`).

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::{components::ActorAttributes, message::AbilityType, tuning::Tuning};

/// The skills a player holds, a key each, an empty key holding none.
#[derive(Clone, Component, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Loadout(pub [Option<AbilityType>; 8]);

impl Loadout {
    /// What a new character holds: a bar a build with nothing of
    /// Knowledge carries
    pub const DEFAULT: Self = Self([
        Some(AbilityType::Frenzy), Some(AbilityType::Overpower), Some(AbilityType::Punish), None,
        Some(AbilityType::Sidestep), Some(AbilityType::Counter), None, None,
    ]);

    /// Every skill a bar may hold, in the order [`AbilityType::ALL`] lists
    /// them: all but the auto-attack, which is no skill
    pub fn pool() -> impl Iterator<Item = AbilityType> {
        AbilityType::ALL.into_iter().filter(|&ability| ability != AbilityType::AutoAttack)
    }

    /// Whether `ability` is on it
    pub fn holds(&self, ability: AbilityType) -> bool {
        self.0.contains(&Some(ability))
    }

    /// The skills on it, in key order
    pub fn skills(&self) -> impl Iterator<Item = AbilityType> + '_ {
        self.0.iter().flatten().copied()
    }

    /// The load it carries, every skill's together
    pub fn load(&self, tuning: &Tuning) -> f32 {
        self.skills().map(|ability| tuning.load(ability)).sum()
    }

    /// Whether every key holds a skill of the pool or none, and no skill
    /// twice
    pub fn sound(&self) -> bool {
        let pooled = self.skills().all(|ability| ability != AbilityType::AutoAttack);
        let distinct = self.0.iter().enumerate().all(|(i, held)| held.is_none() || !self.0[..i].contains(held));
        pooled && distinct
    }

    /// Whether an actor with `attrs` may hold it: `sound`, and no heavier
    /// than its Repertoire
    pub fn fits(&self, tuning: &Tuning, attrs: &ActorAttributes) -> bool {
        self.sound() && self.load(tuning) <= attrs.repertoire(tuning) + f32::EPSILON
    }

    /// The bar with `ability` on key `at`: where another key held it, that
    /// key takes what `at` held, so none is held twice
    pub fn placed(&self, ability: AbilityType, at: usize) -> Self {
        let mut bar = *self;
        if let Some(was) = self.0.iter().position(|&held| held == Some(ability)) {
            bar.0[was] = self.0[at];
        }
        bar.0[at] = Some(ability);
        bar
    }

    /// The bar with key `at` empty
    pub fn cleared(&self, at: usize) -> Self {
        let mut bar = *self;
        bar.0[at] = None;
        bar
    }

    /// The bar as an actor with `attrs` carries it: what it is where it
    /// fits, else its skills let go from the last key back until it does
    pub fn carried(&self, tuning: &Tuning, attrs: &ActorAttributes) -> Self {
        let mut bar = *self;
        for at in (0..bar.0.len()).rev() {
            if bar.load(tuning) <= attrs.repertoire(tuning) + f32::EPSILON {
                break;
            }
            bar.0[at] = None;
        }
        bar
    }
}

impl Default for Loadout {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::Attribute;

    fn learned() -> ActorAttributes {
        ActorAttributes::in_one(Attribute::Knowledge, ActorAttributes::STEPS as i8)
    }

    #[test]
    fn any_skill_fits_any_key_but_none_twice_nor_the_auto_attack() {
        assert!(Loadout::DEFAULT.sound());
        let mut stances = Loadout::DEFAULT;
        stances.0[0] = Some(AbilityType::Lurk);
        stances.0[4] = Some(AbilityType::Vigil);
        assert!(stances.sound(), "stances on a strike's key and a defence's");
        let mut twice = Loadout::DEFAULT;
        twice.0[1] = Some(AbilityType::Frenzy);
        assert!(!twice.sound(), "one skill on two keys");
        let mut auto = Loadout::DEFAULT;
        auto.0[7] = Some(AbilityType::AutoAttack);
        assert!(!auto.sound(), "the auto-attack is no skill");
        assert!(Loadout([None; 8]).sound(), "an empty bar holds nothing twice");
    }

    #[test]
    fn a_bar_holds_what_its_repertoire_carries() {
        let tuning = Tuning::DEFAULT;
        let plain = ActorAttributes::default();
        assert!(Loadout::DEFAULT.fits(&tuning, &plain), "a new character carries its own bar");
        let mut heavier = Loadout::DEFAULT;
        for at in 0..8 {
            if heavier.0[at].is_none() {
                heavier.0[at] = Loadout::pool().find(|&ability| !heavier.holds(ability));
            }
        }
        assert!(!heavier.fits(&tuning, &plain), "a full bar is more than no Knowledge carries");
        assert!(learned().repertoire(&tuning) > plain.repertoire(&tuning), "Knowledge carries more");
        let carried = heavier.carried(&tuning, &plain);
        assert!(carried.fits(&tuning, &plain) && carried.0[0] == heavier.0[0], "let go from the last key back");
        assert_eq!(Loadout::DEFAULT.carried(&tuning, &plain), Loadout::DEFAULT, "a bar that fits is left alone");
    }

    #[test]
    fn placing_a_held_skill_swaps_it_with_the_key_it_goes_to() {
        let fresh = Loadout::DEFAULT.placed(AbilityType::Kick, 2);
        assert_eq!(fresh.0[2], Some(AbilityType::Kick));
        assert!(!fresh.holds(AbilityType::Punish), "a skill held nowhere takes the key's place");
        let swapped = Loadout::DEFAULT.placed(AbilityType::Frenzy, 4);
        assert_eq!((swapped.0[0], swapped.0[4]), (Some(AbilityType::Sidestep), Some(AbilityType::Frenzy)));
        assert!(swapped.sound());
        assert_eq!(Loadout::DEFAULT.placed(AbilityType::Frenzy, 0), Loadout::DEFAULT, "on its own key, nothing changes");
        assert!(!Loadout::DEFAULT.cleared(0).holds(AbilityType::Frenzy));
    }
}
