//! What an admin may turn the drawing of the islands by: how many places an island is
//! given, how near each other they are drawn and how high, and how much rock makes a cavern
//! of one under another. The server draws the clouds by it, and it goes in the cloud, so
//! whoever solves an island solves the same.

/// Each a share in hundredths but the rock, which is in levels.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Shaping {
    /// How many landings an island is given, of what its character has.
    pub landings: u16,
    /// How many of them are drawn beside another, on an ordinary island: near it in the
    /// plan alone, and at whatever height each has of its own.
    pub crowding: u8,
    /// How high everything stands, of what its character and its biome have.
    pub height: u16,
    /// How far under another that asks for some of the same ground a landing lies, at the
    /// least, to be one of its own: any nearer and the two are one.
    pub rock: u8,
}

impl Shaping {
    /// What it is where no admin says otherwise.
    pub const BUILT: Shaping = Shaping { landings: 200, crowding: 75, height: 100, rock: 12 };
}

impl Default for Shaping {
    fn default() -> Self {
        Self::BUILT
    }
}
