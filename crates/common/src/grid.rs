//! The tile grid's dimensions, shared by everything that stands a tile in
//! the world: the server, the client and the arena build their maps on
//! them, and the terrain surface and the dens measure by them.

/// World-space height per z-level: tan 34° over a tile's spacing of
/// `HEX_RADIUS * sqrt(3)`, so a step of one level per tile climbs at the
/// angle loose rock rests at, and walkable ground is one level per tile.
pub const RISE: f32 = 1.168_283;

/// World-space size of one hexagon — centre to vertex. Neighbouring tile
/// centres sit `HEX_RADIUS * sqrt(3)` apart, so together with [`RISE`] this
/// fixes the ratio between a z-level and a tile step, and with it the angle
/// any given gradient reads as on screen.
pub const HEX_RADIUS: f32 = 1.0;

/// World-space distance between adjacent chunk centres: √(3 × the tiles
/// in a chunk) tile radii, √813 ≈ 28.513. What turns a ground distance
/// into a count of chunks.
pub const CHUNK_EXTENT_WU: f32 = 28.5;

/// How far out full tile data is streamed, in chunks by hex distance.
/// Past it the server sends summaries. The band ladder is anchored to it
/// (`summary::BAND_QUALITY_K`), so the bands a client's tiles can build
/// end where the stream does.
pub const FIXED_STREAM_RADIUS: u8 = 21;

/// The stream's reach in world units: the circumradius of the streamed
/// chunks' hexagon, reached only along its six corners. Along its edges
/// the tiles end at the apothem, √3/2 of this, which is what a decision
/// on where tiles are sure to be goes by.
pub const FIXED_STREAM_RADIUS_WU: f32 = FIXED_STREAM_RADIUS as f32 * CHUNK_EXTENT_WU;

/// A tile's ground: the level it stands at on the map, and where its
/// surface runs through, which rounds to that level. Whether a walker may
/// step, what a wall divides and what water covers are the level's; the
/// drawn ground and the feet on it follow the height.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Ground {
    pub z: i32,
    /// The height above the level, in [`Ground::FINE`]ths of one: within
    /// half a level either way.
    pub fine: i8,
}

impl Ground {
    /// How many steps of `fine` make a level.
    pub const FINE: f64 = 256.0;

    /// Ground standing exactly at level `z`.
    pub const fn level(z: i32) -> Self {
        Ground { z, fine: 0 }
    }

    /// The ground whose surface runs through `height`, in levels: its level
    /// is the nearest, a half rounding up.
    pub fn through(height: f64) -> Self {
        let z = (height + 0.5).floor();
        Ground { z: z as i32, fine: ((height - z) * Self::FINE).round().clamp(-128.0, 127.0) as i8 }
    }

    /// The height its surface runs through, in levels above level `from`:
    /// exact however high the ground stands, where a height above zero
    /// would keep only a float's steps.
    pub fn above(self, from: i32) -> f32 {
        (self.z - from) as f32 + self.fine as f32 / Self::FINE as f32
    }

    /// The height its surface runs through, in levels.
    pub fn height(self) -> f64 {
        self.z as f64 + self.fine as f64 / Self::FINE
    }
}

/// How many levels apart two neighbouring tiles stand where the edge
/// between them is jumped: one more than is walked, the height a jump
/// clears.
pub const JUMP: u32 = 2;

/// The fewest levels that stand open over a tile with another above it
/// in its column, before the rock that tile is the top of begins. More
/// than a jump and a body together, so what stands on a tile meets
/// nothing over it.
pub const HEADROOM: i32 = 6;

/// The level of the tile a body has to do with in a column, its feet on
/// the level `feet`: of the column's `tiles`, highest first, each its
/// level and the level the rock over it begins at, none for the one open
/// to the sky, the highest it stands on, steps up or jumps to, or drops
/// to; and where the rock over that reaches down to its feet, or the
/// column holds nothing so low, the tile over it, which is a wall to it.
/// The one rule for which of a column's tiles a thing at a height meets:
/// what moves reads it, and what is drawn.
pub fn stood(tiles: impl IntoIterator<Item = (i32, Option<i32>)>, feet: i32) -> Option<i32> {
    let mut over = None;
    for (level, roof) in tiles {
        if level <= feet + JUMP as i32 {
            let walled = over.filter(|_| roof.is_some_and(|roof| feet >= roof));
            return Some(walled.unwrap_or(level));
        }
        over = Some(level);
    }
    over
}

/// Whether two cells of a level `w` tiles wide, standing at `a` and `b`,
/// are a walk apart: a level at the tiles, and at a wider level as far as
/// ground climbs across a cell at [`CLIMB`], so a slope is one surface at
/// every level and a plateau's edge stands a face at every level. The one
/// rule for the edge between two
/// neighbours, by the levels they stand at and nothing else: a walk is
/// crossed either way and drawn as one surface ([`crate::corner::meet`]);
/// any other edge is dropped off going down, stands a face, and going up
/// is topped only by what has left the ground and risen to the level it
/// stands at.
pub const fn walked(a: i32, b: i32, w: u32) -> bool {
    a.abs_diff(b) <= (w * CLIMB.0).div_ceil(CLIMB.1)
}

/// The steepest ground that is one surface at a level wider than the
/// tiles, in levels to tiles: the steepest a face is left to slope. At
/// the tiles it comes to the one level a walker takes.
pub const CLIMB: (u32, u32) = (6, 10);

/// The water over a tile: its surface, the level it stands at and the
/// height it runs through, and the way it runs, a river's along its
/// course, or still.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Water {
    pub surface: Ground,
    /// The way it runs, one of [`Water::WAYS`] round the compass from
    /// one, and none where it stands still.
    course: u8,
}

impl Water {
    /// How many ways water is told to run.
    pub const WAYS: u8 = 255;

    /// Water standing still at `surface`.
    pub const fn still(surface: Ground) -> Self {
        Water { surface, course: 0 }
    }

    /// Water at `surface` running the way `(x, y)` points in the world's
    /// plane, still where that points nowhere.
    pub fn running(surface: Ground, (x, y): (f64, f64)) -> Self {
        if x.hypot(y) < 1e-9 {
            return Water::still(surface);
        }
        let turn = y.atan2(x).rem_euclid(std::f64::consts::TAU) / std::f64::consts::TAU;
        Water { surface, course: 1 + ((turn * Self::WAYS as f64).round() as u32 % Self::WAYS as u32) as u8 }
    }

    /// The way it runs, a unit `(x, y)` in the world's plane; None where
    /// it stands still.
    pub fn way(self) -> Option<(f32, f32)> {
        let turn = self.course.checked_sub(1)? as f32 / Self::WAYS as f32 * std::f32::consts::TAU;
        Some((turn.cos(), turn.sin()))
    }
}

impl From<Ground> for Water {
    fn from(surface: Ground) -> Self {
        Water::still(surface)
    }
}

impl From<i32> for Water {
    fn from(level: i32) -> Self {
        Water::still(Ground::level(level))
    }
}

impl From<i32> for Ground {
    fn from(z: i32) -> Self {
        Ground::level(z)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A walk is the same from either side, at any levels, and holds to
    /// a level apart on the tiles and no further.
    #[test]
    fn a_walk_is_the_same_from_either_side() {
        let levels = [i32::MIN, i32::MIN + 1, -2_000, -7, -6, -5, -2, -1, 0, 1, 2, 3, 5, 6, 7, 2_000, i32::MAX - 1, i32::MAX];
        for a in levels.into_iter().chain(-40..=40) {
            for b in levels.into_iter().chain(-40..=40) {
                assert_eq!(walked(a, b, 1), walked(b, a, 1), "{a} and {b}");
            }
        }
        let apart = |apart: i32| walked(100, 100 + apart, 1);
        assert_eq!((apart(0), apart(1), apart(2), apart(i32::MAX - 100)), (true, true, false, false));
    }

    /// A body meets the highest tile it stands on, steps or jumps to, or
    /// drops to, and the tile over that where its rock reaches down to
    /// the body's feet or the column holds nothing so low.
    #[test]
    fn a_body_meets_the_tile_at_its_height() {
        // Open ground at 20 over a floor at 5 whose rock begins at 12.
        let column = [(20, None), (5, Some(12))];
        let met = |feet: i32| stood(column, feet);
        assert_eq!((met(30), met(20), met(18)), (Some(20), Some(20), Some(20)), "on it, and within a jump under it");
        assert_eq!((met(17), met(12)), (Some(20), Some(20)), "in the rock over the floor, which is a wall");
        assert_eq!((met(11), met(5), met(3)), (Some(5), Some(5), Some(5)), "under the rock, on the floor or a jump under it");
        assert_eq!(met(2), Some(5), "under every tile, the lowest is a wall");
        assert_eq!(stood(std::iter::empty(), 0), None);
    }

    /// A height's ground stands at its nearest level and runs through the
    /// height to within a step of `fine`, at any height.
    #[test]
    fn ground_keeps_its_level_and_its_height() {
        for base in [-40_000.0, -1.0, 0.0, 7.0, 300.0, 2_000_000.0] {
            for k in -8..=8 {
                let height = base + k as f64 / 16.0;
                let ground = Ground::through(height);
                assert_eq!(ground.z as f64, (height + 0.5).floor(), "{height}");
                assert!((ground.height() - height).abs() <= 1.0 / Ground::FINE, "{height} kept as {}", ground.height());
                assert!((ground.above(ground.z) as f64 - (ground.height() - ground.z as f64)).abs() < 1e-6);
            }
        }
        assert_eq!(Ground::from(5), Ground::through(5.0));
    }
}
