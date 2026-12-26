//! The animals that wander an island in herds: what each is drawn as, whose
//! way of fighting it has, and how many go together.
//!
//! An animal fights as one of the archetypes does, by its cycle and its
//! build, so a kind added here needs nothing tuned; or, the build an
//! archetype's, in a cycle of blows of its own ([`Animal::cycle`]).

use common::den::Habitat;
use serde::{Deserialize, Serialize};

use crate::{archetype::EnemyArchetype, message::AbilityType};

/// A kind of animal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Animal {
    Pig,
    Goat,
    Puma,
    /// A monster of one, longer than a tile. Unbuilt: where it lives; it stands
    /// only where the dev console puts it.
    Salamander,
    /// A ratfolk, on two legs. Unbuilt: where it lives; it stands only where
    /// the dev console puts it.
    Rat,
}

impl Animal {
    pub const ALL: [Self; 5] = [Self::Pig, Self::Goat, Self::Puma, Self::Salamander, Self::Rat];

    /// The number a store keeps the animal by, of one series with the
    /// archetypes' ([`EnemyArchetype::id`]): given once, and never again.
    pub fn id(self) -> u32 {
        match self {
            Self::Pig => 7,
            Self::Goat => 8,
            Self::Puma => 9,
            Self::Salamander => 10,
            Self::Rat => 11,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Pig => "Wild Pig",
            Self::Goat => "Goat",
            Self::Puma => "Puma",
            Self::Salamander => "Salamander",
            Self::Rat => "Ratfolk",
        }
    }

    /// The body it is drawn with, by the stem of its rig under `actors/`.
    pub const fn body(self) -> &'static str {
        match self {
            Self::Pig => "pig",
            Self::Goat => "goat",
            Self::Puma => "puma",
            Self::Salamander => "salamander",
            Self::Rat => "rat",
        }
    }

    /// The archetype it fights as: a pig rips, rips and charges, a goat butts,
    /// springs clear and charges back in, a puma and a rat strike from hiding. A
    /// salamander has its build alone.
    pub const fn fights_as(self) -> EnemyArchetype {
        match self {
            Self::Pig => EnemyArchetype::Berserker,
            Self::Goat => EnemyArchetype::Skirmisher,
            Self::Puma | Self::Rat => EnemyArchetype::Ambusher,
            Self::Salamander => EnemyArchetype::Juggernaut,
        }
    }

    /// The blows it strikes, in their order, where they are its own and not
    /// the archetype's it fights as.
    pub const fn cycle(self) -> Option<&'static [AbilityType]> {
        match self {
            Self::Salamander => Some(&[AbilityType::Snap, AbilityType::Swipe]),
            Self::Pig | Self::Goat | Self::Puma | Self::Rat => None,
        }
    }

    /// The animal that grazes on ground of `habitat`: goats in the heights,
    /// pigs in the rest. A puma lives on any.
    pub fn grazing_on(habitat: Habitat) -> Self {
        match habitat {
            Habitat::Rock | Habitat::Range => Self::Goat,
            Habitat::River | Habitat::Open | Habitat::Woods | Habitat::Scrub => Self::Pig,
        }
    }

    /// The fewest and the most that go together.
    pub const fn together(self) -> (u8, u8) {
        match self {
            Self::Pig | Self::Goat | Self::Rat => (3, 5),
            Self::Puma => (1, 2),
            Self::Salamander => (1, 1),
        }
    }

    /// How many levels below the country's it is: the more go together, the
    /// further, since a herd that strolls close is met close.
    pub const fn below(self) -> u8 {
        match self {
            Self::Pig | Self::Goat | Self::Rat => 6,
            Self::Puma => 2,
            Self::Salamander => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One number names one kind of creature, or what one leaves is kept as
    /// another's.
    #[test]
    fn no_animal_shares_a_number_a_name_or_a_body() {
        let mut ids: Vec<u32> = EnemyArchetype::ALL.map(EnemyArchetype::id).into_iter().chain(Animal::ALL.map(Animal::id)).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), EnemyArchetype::ALL.len() + Animal::ALL.len());
        for (i, a) in Animal::ALL.into_iter().enumerate() {
            assert!(a.together().0 >= 1 && a.together().0 <= a.together().1);
            for b in &Animal::ALL[i + 1..] {
                assert!(a.name() != b.name() && a.body() != b.body());
            }
        }
    }

    #[test]
    fn every_animal_has_a_body() {
        for animal in Animal::ALL {
            assert!(common::body::height(animal.body()).is_some(), "{animal:?} has a rig");
        }
    }

    /// A herd's way goes through water.
    #[test]
    fn what_goes_in_a_herd_floats() {
        for animal in Habitat::ALL.into_iter().map(Animal::grazing_on).chain([Animal::Puma]) {
            assert!(common::body::waterline(animal.body()).is_some(), "{animal:?} floats");
        }
    }
}
