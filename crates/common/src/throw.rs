//! A bouncer's throw: whoever comes onto one goes up as many levels as it
//! throws and comes down again by the same pull, a fall run from before
//! its top. The world lays bouncers by this arc and the physics flies it.

/// How fast a fall gathers speed and a throw loses it, in levels a
/// millisecond squared.
pub const PULL: f32 = 2.5e-5;

/// The most levels a bouncer throws: as many as a tile's cover has the
/// room to say.
pub const MOST: u8 = 94;

/// What the world lays its bouncers by: part of what an island is solved
/// from, so whoever solves it lays the same ones.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Bounds {
    /// How far the top of a wall is to walk to from its foot, in tiles, at the
    /// least, for one to stand there (`Setting::BouncerWalk`).
    pub far: u32,
    /// The most levels one throws (`Setting::BouncerHeight`).
    pub high: u8,
}

impl Bounds {
    /// What they are where no admin says otherwise.
    pub const BUILT: Bounds = Bounds { far: 200, high: 50 };
}

impl Default for Bounds {
    fn default() -> Self {
        Self::BUILT
    }
}

/// How long a throw of so many levels goes up, in milliseconds.
pub fn lasts(levels: f64) -> f64 {
    (2.0 * levels.max(0.0) / PULL as f64).sqrt()
}
