//! What an island is but for its shape: the colour of its ground, its rock and
//! what grows on it.

use crate::Rock;

/// What an island is but for its shape. An island is of one whole, and the sea is
/// where one ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Biome {
    Meadow,
    Marsh,
    Pinewood,
    Highland,
    Savanna,
    Desert,
    Cinder,
}

impl Biome {
    /// Each by its place, which is what the shaders have its colours by
    /// (`shaders/biome.wesl`).
    pub const ALL: [Biome; 7] = [Biome::Meadow, Biome::Marsh, Biome::Pinewood, Biome::Highland, Biome::Savanna, Biome::Desert, Biome::Cinder];

    pub fn name(self) -> &'static str {
        match self {
            Biome::Meadow => "meadow",
            Biome::Marsh => "marsh",
            Biome::Pinewood => "pinewood",
            Biome::Highland => "highland",
            Biome::Savanna => "savanna",
            Biome::Desert => "desert",
            Biome::Cinder => "cinder",
        }
    }

    /// The rock its islands are of, from their shores to their tops.
    pub fn rock(self) -> Rock {
        match self {
            Biome::Meadow | Biome::Savanna | Biome::Desert => Rock::Sandstone,
            Biome::Marsh | Biome::Highland => Rock::Limestone,
            Biome::Pinewood | Biome::Cinder => Rock::Basement,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shaders find a biome's colours by its place among them all.
    #[test]
    fn each_is_at_its_own_place() {
        for (k, biome) in Biome::ALL.into_iter().enumerate() {
            assert_eq!(biome as usize, k);
        }
    }
}
