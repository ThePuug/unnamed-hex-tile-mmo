//! Runes: a while of something on a place. A rune is cut on the tile at its
//! own distance along its caster's heading and lays down ahead of time what
//! skills spend, for them to cash there. One rune stands to a
//! tile, and an actor keeps one of each kind; a blow that lands on it
//! strikes it down.
//!
//! Each rune is cut by its own skill ([`Rune::ability`]).

use serde::{Deserialize, Serialize};

use crate::message::AbilityType;

/// What a rune works on
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum RuneKind {
    /// Moves or turns every foe in its reach, pulse by pulse, each pulse
    /// measured from the rune wherever the foe stands as it ends
    Control,
    /// Changes the blows struck from its reach
    Damage,
    /// Changes what lands on allies in its reach
    Support,
}

/// The runes
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub enum Rune {
    /// Blows struck from its reach land harder
    Empower,
    /// Turns every foe in its reach to face the rune, its back to a
    /// striker beyond
    Distract,
    /// Drags every foe in its reach all the way to the rune, from wherever
    /// it stands as the drag lands
    Drag,
    /// Pushes every foe in its reach straight away from the rune
    Push,
    /// Every hit struck from its reach by its caster's side, auto-attacks
    /// included, leaves a wound beside its blow, each its own and ticking
    /// each second
    SharpenedBlades,
    /// The next skill a foe lands on an ally in its reach lands lighter,
    /// and spends it
    Ward,
}

impl Rune {
    pub const ALL: [Rune; 6] = [Rune::Empower, Rune::Distract, Rune::Drag, Rune::Push, Rune::SharpenedBlades, Rune::Ward];

    pub fn kind(self) -> RuneKind {
        match self {
            Rune::Distract | Rune::Drag | Rune::Push => RuneKind::Control,
            Rune::Empower | Rune::SharpenedBlades => RuneKind::Damage,
            Rune::Ward => RuneKind::Support,
        }
    }

    /// The skill that cuts it
    pub fn ability(self) -> AbilityType {
        match self {
            Rune::Empower => AbilityType::Empower,
            Rune::Distract => AbilityType::Distract,
            Rune::Drag => AbilityType::Drag,
            Rune::Push => AbilityType::Push,
            Rune::SharpenedBlades => AbilityType::SharpenedBlades,
            Rune::Ward => AbilityType::Ward,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rune_and_the_skill_that_cuts_it_name_each_other() {
        for rune in Rune::ALL {
            assert_eq!(rune.ability().rune(), Some(rune));
        }
        for ability in AbilityType::ALL {
            if let Some(rune) = ability.rune() {
                assert_eq!(rune.ability(), ability);
            }
            assert_eq!(ability.rune().is_some(), ability.kind() == crate::message::SkillKind::Rune, "{ability:?}");
        }
    }

    #[test]
    fn an_actor_keeps_one_rune_of_each_kind_and_every_kind_has_one() {
        for kind in [RuneKind::Control, RuneKind::Damage, RuneKind::Support] {
            assert!(Rune::ALL.iter().any(|rune| rune.kind() == kind), "{kind:?}");
        }
    }
}
