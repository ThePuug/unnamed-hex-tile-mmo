//! How high the ground stands against the sky from each place, toward
//! where the sun stands at a few moments of its day: what the land's own
//! shadows are drawn from. A place is in a hill's shadow while the sun is
//! cast from lower than the hill stands from there, so a number to each
//! of those moments, read between them as the sun goes, is the whole of a
//! day's shadow at that place, and the edge it draws moves as the sun
//! does with nothing of a shadow map's grain in it.
//!
//! The ground is held as the levels a client draws it in, the tiles
//! first, each a square of the level's own cells on the summary lattice
//! about its own centre, the finest innermost. A place looks along a bearing in steps that lengthen
//! as they go, reading the finest level near it and coarser ones further
//! out, so far ground costs no more than near.

use crate::grid::HEX_RADIUS;

/// How many levels of ground are held, the finest first: the tiles, and
/// each next three times as wide.
pub const LEVELS: usize = 4;
/// How many moments of the sun's day a horizon is told toward.
pub const WAYS: usize = 4;
/// Those moments, as how far the sun has gone round its path from its
/// rising, in radians: the first of them, and how far apart they stand.
/// The first is where a sun cast from its lowest stands, and the last as
/// far short of its setting.
pub const FIRST_SUN: f32 = 0.2618;
pub const SUN_APART: f32 = (std::f32::consts::PI - 2.0 * FIRST_SUN) / (WAYS - 1) as f32;
/// A level's cells along each side of its square.
pub const SIDE: usize = 256;
/// The steepest a horizon is told, as a tangent: the foot of a wall.
pub const STEEPEST: f32 = 8.0;

/// The ways over the ground toward the sun at each of its moments, east
/// being `+x` and south `+z`, its whole path leaning `lean` toward the
/// south as a tangent.
pub fn bearings(lean: f32) -> [(f32, f32); WAYS] {
    std::array::from_fn(|way| {
        let east = (FIRST_SUN + SUN_APART * way as f32).cos();
        let long = east.hypot(lean);
        (east / long, lean / long)
    })
}

/// How many cells of a level a look goes before it reads the next level
/// out, and how much longer each step is than the way come so far, once
/// that is more than a cell.
const NEAR_CELLS: f32 = 32.0;
const LENGTHENS: f32 = 0.08;

/// One level's ground: the heights of its cells in world units, cell
/// `(i, j)` the summary `(origin.0 + i, origin.1 + j)` of a lattice `scale`
/// tiles to a cell, and NaN where the height is not known.
#[derive(Clone)]
pub struct Level {
    pub scale: i32,
    pub origin: (i32, i32),
    pub heights: Vec<f32>,
}

impl Level {
    /// A level of unknown ground.
    pub fn unknown(scale: i32, origin: (i32, i32)) -> Self {
        Level { scale, origin, heights: vec![f32::NAN; SIDE * SIDE] }
    }

    /// The level about the tile `(q, r)`: its square centred on the cell
    /// holding the tile.
    pub fn about(scale: i32, (q, r): (i32, i32)) -> Self {
        let half = (SIDE / 2) as i32;
        Level::unknown(scale, (q.div_euclid(scale) - half, r.div_euclid(scale) - half))
    }

    /// The centre tile of cell `(i, j)`.
    pub fn tile(&self, i: usize, j: usize) -> (i32, i32) {
        ((self.origin.0 + i as i32) * self.scale, (self.origin.1 + j as i32) * self.scale)
    }

    /// The distance between two cells' centres, in world units.
    pub fn width(&self) -> f32 {
        3f32.sqrt() * HEX_RADIUS * self.scale as f32
    }

    /// The height at a point `(q, r)` tiles from `anchor`, between the three
    /// cells round it; None off the square or where one of them is unknown.
    fn height(&self, anchor: (i32, i32), (q, r): (f32, f32)) -> Option<f32> {
        // The anchor's place on this level's square, in whole tiles: only
        // the difference is ever a float.
        let (oq, or) = (anchor.0 - self.origin.0 * self.scale, anchor.1 - self.origin.1 * self.scale);
        let (x, y) = ((q + oq as f32) / self.scale as f32, (r + or as f32) / self.scale as f32);
        let (bx, by) = (x.floor(), y.floor());
        if bx < 0.0 || by < 0.0 || bx >= (SIDE - 1) as f32 || by >= (SIDE - 1) as f32 {
            return None;
        }
        let (i, j, fx, fy) = (bx as usize, by as usize, x - bx, y - by);
        let at = |i: usize, j: usize| self.heights[j * SIDE + i];
        let h = if fx + fy < 1.0 {
            at(i, j) * (1.0 - fx - fy) + at(i + 1, j) * fx + at(i, j + 1) * fy
        } else {
            at(i + 1, j + 1) * (fx + fy - 1.0) + at(i + 1, j) * (1.0 - fy) + at(i, j + 1) * (1.0 - fx)
        };
        (!h.is_nan()).then_some(h)
    }
}

/// A point `(x, z)` world units from a tile, as tiles `(q, r)` from it.
fn tiles((x, z): (f32, f32)) -> (f32, f32) {
    let q = x / (1.5 * HEX_RADIUS);
    (q, z / (3f32.sqrt() * HEX_RADIUS) - 0.5 * q)
}

/// A tile `(q, r)` tiles from another, as world units `(x, z)` from it.
fn world((q, r): (f32, f32)) -> (f32, f32) {
    (1.5 * HEX_RADIUS * q, 3f32.sqrt() * HEX_RADIUS * (r + 0.5 * q))
}

/// The horizon of every cell of each level that is `due`, finest first,
/// and nothing for the others: for each cell and each of `bearings`, a
/// unit way over the ground, the tangent of how high the ground stands
/// against the sky that way, nothing where it stands no higher than the
/// cell and never more than [`STEEPEST`]. Ground lower than `least`
/// against the sky is not looked for: a sun never cast from under that is
/// never behind it. A cell of unknown height has none.
pub fn horizons(ground: &[Level; LEVELS], bearings: [(f32, f32); WAYS], least: f32, due: [bool; LEVELS]) -> [Vec<[f32; WAYS]>; LEVELS] {
    let top = ground.iter().flat_map(|level| &level.heights).copied().filter(|h| !h.is_nan()).fold(f32::NEG_INFINITY, f32::max);
    std::array::from_fn(|k| {
        if !due[k] {
            return Vec::new();
        }
        let level = &ground[k];
        let anchor = level.tile(0, 0);
        let mut out = vec![[0.0; WAYS]; SIDE * SIDE];
        for j in 0..SIDE {
            for i in 0..SIDE {
                let own = level.heights[j * SIDE + i];
                if own.is_nan() {
                    continue;
                }
                let from = world(((i as i32 * level.scale) as f32, (j as i32 * level.scale) as f32));
                for (way, bearing) in bearings.into_iter().enumerate() {
                    out[j * SIDE + i][way] = stands(ground, k, anchor, from, own, bearing, least, top);
                }
            }
        }
        out
    })
}

/// How high the ground stands against the sky from a place of height
/// `own`, `from` world units from the tile `anchor`, looking along
/// `bearing` from level `k` outward.
#[allow(clippy::too_many_arguments)]
fn stands(ground: &[Level; LEVELS], k: usize, anchor: (i32, i32), from: (f32, f32), own: f32, bearing: (f32, f32), least: f32, top: f32) -> f32 {
    let (mut best, mut reads, mut far) = (0.0f32, k, ground[k].width());
    // Nothing further off can stand higher against the sky than the
    // highest ground there is would from here.
    while top - own > best.max(least) * far && best < STEEPEST {
        while reads + 1 < LEVELS && far > NEAR_CELLS * ground[reads].width() {
            reads += 1;
        }
        let at = tiles((from.0 + bearing.0 * far, from.1 + bearing.1 * far));
        let Some(height) = ground[reads..].iter().find_map(|level| level.height(anchor, at)) else {
            // Off every level, or into ground not yet known: a hole in
            // the middle is stepped over, the rim is the end.
            if ground[LEVELS - 1].height(anchor, at).is_none() && off(&ground[LEVELS - 1], anchor, at) {
                break;
            }
            far += ground[reads].width().max(LENGTHENS * far);
            continue;
        };
        best = best.max((height - own) / far);
        far += ground[reads].width().max(LENGTHENS * far);
    }
    best.min(STEEPEST)
}

/// Whether a point lies off a level's square.
fn off(level: &Level, anchor: (i32, i32), (q, r): (f32, f32)) -> bool {
    let (oq, or) = (anchor.0 - level.origin.0 * level.scale, anchor.1 - level.origin.1 * level.scale);
    let (x, y) = ((q + oq as f32) / level.scale as f32, (r + or as f32) / level.scale as f32);
    x < 0.0 || y < 0.0 || x >= (SIDE - 1) as f32 || y >= (SIDE - 1) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    const EAST: (f32, f32) = (1.0, 0.0);
    const WEST: (f32, f32) = (-1.0, 0.0);
    const WAYS_EW: [(f32, f32); WAYS] = [EAST, EAST, WEST, WEST];
    const ALL: [bool; LEVELS] = [true; LEVELS];

    /// The levels about one tile, each cell's height `shape` of where
    /// its centre lies in world units from that tile.
    fn land(shape: impl Fn(f32, f32) -> f32) -> [Level; LEVELS] {
        std::array::from_fn(|k| {
            let mut level = Level::about(3i32.pow(k as u32), (0, 0));
            for j in 0..SIDE {
                for i in 0..SIDE {
                    let (q, r) = level.tile(i, j);
                    let (x, z) = world((q as f32, r as f32));
                    level.heights[j * SIDE + i] = shape(x, z);
                }
            }
            level
        })
    }

    fn cell(level: &Level, x: f32) -> usize {
        let (q, _) = tiles((x, 0.0));
        let i = (q / level.scale as f32).round() as i32 - level.origin.0;
        let j = -((q / level.scale as f32).round() as i32) / 2 - level.origin.1;
        j as usize * SIDE + i as usize
    }

    #[test]
    fn level_ground_has_no_horizon() {
        let found = horizons(&land(|_, _| 7.0), WAYS_EW, 0.0, ALL);
        assert!(found.iter().flatten().all(|h| *h == [0.0; WAYS]));
    }

    /// A ridge running north and south stands against the morning sky
    /// from the ground west of it and against the evening sky from the
    /// ground east of it, and higher the nearer the ground lies to it.
    #[test]
    fn a_ridge_stands_against_the_sky_on_the_side_it_is_seen_from() {
        let ridge = |x: f32, _: f32| 60.0 * (1.0 - (x / 40.0).abs()).max(0.0);
        let ground = land(ridge);
        let found = horizons(&ground, WAYS_EW, 0.0, ALL);
        let at = |x: f32| found[1][cell(&ground[1], x)];
        let (near, far) = (at(-80.0), at(-300.0));
        assert!(near[0] > far[0] && far[0] > 0.0, "morning: {near:?} then {far:?}");
        assert_eq!((near[3], far[3]), (0.0, 0.0));
        let east = at(120.0);
        assert!(east[3] > 0.0 && east[0] == 0.0, "evening: {east:?}");
    }

    /// The ridge is found from ground only a coarser level holds, past
    /// the finest level's square.
    #[test]
    fn far_ground_sees_a_ridge_through_the_coarser_levels() {
        let ground = land(|x: f32, _: f32| 200.0 * (1.0 - (x / 150.0).abs()).max(0.0));
        let found = horizons(&ground, WAYS_EW, 0.0, ALL);
        let far = found[2][cell(&ground[2], -1200.0)];
        assert!(far[0] > 0.1 && far[0] < 0.2, "a 200-high ridge from 1200 off: {far:?}");
    }

    /// Ground too low against the sky to hide the lowest sun is not found.
    #[test]
    fn ground_under_the_lowest_sun_is_left_out() {
        let ground = land(|x: f32, _: f32| 20.0 * (1.0 - (x / 40.0).abs()).max(0.0));
        let found = horizons(&ground, WAYS_EW, 0.25, ALL);
        assert_eq!(found[1][cell(&ground[1], -400.0)][0], 0.0);
    }

    /// The tiles' own level finds a ledge a coarser level's cells would
    /// smooth away, from the tile under it.
    #[test]
    fn the_tiles_see_a_ledge_beside_them() {
        let ground = land(|x: f32, _: f32| if x > 0.5 { 3.0 } else { 0.0 });
        let found = horizons(&ground, WAYS_EW, 0.0, ALL);
        let under = found[0][cell(&ground[0], -1.5)];
        assert!(under[0] > 0.0 && under[3] == 0.0, "under the ledge: {under:?}");
    }

    /// A level not due is not looked over.
    #[test]
    fn a_level_not_due_tells_nothing() {
        let found = horizons(&land(|x, _| x.max(0.0)), WAYS_EW, 0.0, [true, false, false, true]);
        assert!(found[1].is_empty() && found[2].is_empty() && found[0].len() == SIDE * SIDE);
    }

    /// The sun's bearings run from near east round to near west, by way
    /// of the south where its path leans there.
    #[test]
    fn the_bearings_follow_the_sun_round() {
        let ways = bearings(0.4);
        assert!(ways[0].0 > 0.8 && ways[WAYS - 1].0 < -0.8);
        assert!(ways.iter().all(|way| way.1 > 0.0 && (way.0.hypot(way.1) - 1.0).abs() < 1e-5));
        assert!(ways.windows(2).all(|pair| pair[1].0 < pair[0].0));
        assert!(bearings(0.0).iter().all(|way| way.1 == 0.0));
    }

    /// How long the three levels take over rough ground. Run with
    /// `cargo test -p common --release horizon -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn timing() {
        let rough = |x: f32, z: f32| 80.0 * ((x * 0.004).sin() * (z * 0.003).cos()) + 30.0 * ((x * 0.021).cos() * (z * 0.017).sin()) + 250.0 * (-((x - 900.0).powi(2) + z * z) / 400_000.0).exp();
        let ground = land(rough);
        for least in [0.0, 14f32.to_radians().tan()] {
            let began = std::time::Instant::now();
            let found = horizons(&ground, bearings(0.3), least, ALL);
            let shaded = found.iter().flatten().filter(|h| h[0] > 14f32.to_radians().tan()).count();
            println!("least {least:.3}: {:?} for {} cells, {shaded} in morning shade at the lowest sun", began.elapsed(), LEVELS * SIDE * SIDE);
        }
    }
}
