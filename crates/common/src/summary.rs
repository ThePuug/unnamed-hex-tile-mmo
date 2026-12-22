//! The widths the ground is read at past a tile's own, and where the
//! tiles' band ends: what has no Bevy sizes itself by these.

/// The levels the land's shade is read at (`crate::horizon`), each a
/// radius whose width, 2r + 1 tiles, is three times the last: 1, 3, 9 and
/// 27. The tiles are the first, and the band ladder is sized by them.
pub const LOD_LEVELS: [u32; 4] = [0, 1, 4, 13];

/// Camera distance, in world units, to a tile of summary width: the
/// bands' quality. A level's band ends at `(2r+1)·2·K − CAMERA_DISTANCE`
/// ([`threshold_horiz`]). Anchored so the first summary level's band ends
/// on the stream's reach: the edge between tiles a client holds and
/// summaries it is sent is then a band's edge, and no band has both.
pub const BAND_QUALITY_K: f32 = (crate::grid::FIXED_STREAM_RADIUS_WU + crate::camera::CAMERA_DISTANCE) / 6.0;

/// Ground distance from the player at which the tiles' band ends. Set by
/// what the tiles cost to draw, not by the ladder's ratio; inside the
/// stream radius, where the first level's band ends, so that level has a
/// band to stand its trees on.
pub const TILES_REACH_WU: f32 = 346.0;

/// Ground distance from the player at which level `r`'s band ends: the
/// tiles' at [`TILES_REACH_WU`], and a level's above them by its width. At
/// horizontal distance D the worst-case camera-to-ground distance is
/// D + CAMERA_DISTANCE, so the camera-distance threshold
/// `(2r+1)·2·BAND_QUALITY_K` is brought back to the ground by that much.
pub const fn threshold_horiz(r: u32) -> f32 {
    if r == 0 {
        return TILES_REACH_WU;
    }
    let scale = (2 * r + 1) as f32;
    (scale * 2.0 * BAND_QUALITY_K - crate::camera::CAMERA_DISTANCE).max(0.0)
}

/// The width of a summary of radius `r`, in tiles: the step of its lattice.
pub fn scale(r: u32) -> i32 {
    2 * r as i32 + 1
}

/// How many tiles an outcrop is read from, and how many parts a wide
/// cell's canopy is told in (`crate::cover`).
pub const SAMPLES: usize = 7;
pub const PARTS: usize = 9;
