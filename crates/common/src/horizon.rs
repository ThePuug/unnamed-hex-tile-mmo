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
//!
//! Ground is looked over a block of cells at a time, and only where it is
//! due ([`due`]): the blocks whose ground changed, the finer ground under
//! them, and the ground down the sun's ways from them that a look would
//! read them from. A chunk of tiles arriving is looked over with the few
//! blocks it can stand against the sky of, never the whole level.

use crate::grid::{HEX_RADIUS, RISE};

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
/// A level's cells along each side of its square: enough that each
/// level's holds the band the level is drawn in, the tiles' the widest in
/// its own cells (client `plugins::horizon`).
pub const SIDE: usize = 512;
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
/// A look's first steps over the tiles, as a share of one: short enough
/// that none goes over a cliff's lip between two of them. Over a coarser
/// level, whose cells hold no lip, they are a cell.
const TILE_STEP: f32 = 1.0 / 3.0;
/// How far apart in height, in world units, two tiles stand with a cliff
/// between them and not a slope: past what a walk is.
const CLIFF: f32 = 1.6 * RISE;

/// A block's cells along each side: what is due is told a block at a time.
pub const BLOCK: usize = 16;
/// A level's blocks along each side of its square.
pub const BLOCKS: usize = SIDE / BLOCK;

/// Which blocks of each level are looked over, block `(i, j)` at
/// `j * BLOCKS + i`.
pub type Due = [Vec<bool>; LEVELS];

/// Every block of every level.
pub fn all_due() -> Due {
    std::array::from_fn(|_| vec![true; BLOCKS * BLOCKS])
}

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

    /// The height of the lattice cell `(i, j)` from this level's first,
    /// unknown off its square.
    fn held(&self, i: i32, j: i32) -> f32 {
        let on = |x: i32| (0..SIDE as i32).contains(&x);
        if on(i) && on(j) { self.heights[j as usize * SIDE + i as usize] } else { f32::NAN }
    }

    /// The cell of this level a point `at` world units from the tile
    /// `anchor` lies nearest along both axes, or None off the square.
    fn cell(&self, anchor: (i32, i32), at: (f32, f32)) -> Option<(usize, usize)> {
        let (q, r) = tiles(at);
        let (oq, or) = (anchor.0 - self.origin.0 * self.scale, anchor.1 - self.origin.1 * self.scale);
        let (x, y) = (((q + oq as f32) / self.scale as f32).round(), ((r + or as f32) / self.scale as f32).round());
        let side = SIDE as f32;
        (x >= 0.0 && y >= 0.0 && x < side && y < side).then_some((x as usize, y as usize))
    }

    /// The distance between two cells' centres, in world units.
    pub fn width(&self) -> f32 {
        3f32.sqrt() * HEX_RADIUS * self.scale as f32
    }

    /// How far apart a look's reads of this level are at the least, in world
    /// units.
    fn step(&self) -> f32 {
        self.width() * if self.scale == 1 { TILE_STEP } else { 1.0 }
    }

    /// The height at a point `(q, r)` tiles from `anchor`, between the three
    /// cells round it; None off the square or where one of them is unknown.
    /// Tiles a cliff apart have no slope between them: the point is on the
    /// ground of the nearest, as high as that runs.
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
        let round = if fx + fy < 1.0 {
            [(at(i, j), 1.0 - fx - fy), (at(i + 1, j), fx), (at(i, j + 1), fy)]
        } else {
            [(at(i + 1, j + 1), fx + fy - 1.0), (at(i + 1, j), 1.0 - fy), (at(i, j + 1), 1.0 - fx)]
        };
        let nearest = round.into_iter().fold((0.0, -1.0), |near, cell| if cell.1 > near.1 { cell } else { near }).0;
        let off = |h: f32| self.scale == 1 && (h - nearest).abs() > CLIFF;
        let h: f32 = round.into_iter().map(|(h, share)| share * if off(h) { nearest } else { h }).sum();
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

/// Which blocks are due, the ground having been `before` and being `now`:
/// each block holding a cell whose height changed, told by the lattice
/// cell whichever way the level's square has moved; the blocks of every
/// finer level under it; and, at its own level and each finer, the blocks
/// down each of `bearings` from it as far as a look reads its level, which
/// is as far as it could have stood against their sky. Ground no lower
/// than `least` against the sky is all a look seeks, so nothing is due
/// further off than the highest ground could stand that high from the
/// lowest.
pub fn due(before: &[Level; LEVELS], now: &[Level; LEVELS], bearings: [(f32, f32); WAYS], least: f32) -> Due {
    let anchor = now[0].tile(0, 0);
    let known = || now.iter().flat_map(|level| &level.heights).copied().filter(|h| !h.is_nan());
    let (top, low) = (known().fold(f32::NEG_INFINITY, f32::max), known().fold(f32::INFINITY, f32::min));
    let reach = if least > 0.0 { ((top - low) / least).max(0.0) } else { f32::INFINITY };
    let mut due: Due = std::array::from_fn(|_| vec![false; BLOCKS * BLOCKS]);
    let mut left = [BLOCKS * BLOCKS; LEVELS];
    // The widest level first: its ground is read from furthest, and a
    // level wholly due already is not marked again.
    for l in (0..LEVELS).rev() {
        let (level, was) = (&now[l], &before[l]);
        let shift = (level.origin.0 - was.origin.0, level.origin.1 - was.origin.1);
        let block = BLOCK as f32 * level.width();
        let read = if l + 1 < LEVELS { NEAR_CELLS * level.width() } else { f32::INFINITY };
        for bj in 0..BLOCKS {
            for bi in 0..BLOCKS {
                let changed = (0..BLOCK * BLOCK).any(|c| {
                    let (i, j) = (bi * BLOCK + c % BLOCK, bj * BLOCK + c / BLOCK);
                    level.heights[j * SIDE + i].to_bits() != was.held(i as i32 + shift.0, j as i32 + shift.1).to_bits()
                });
                if !changed {
                    continue;
                }
                let (q, r) = level.tile(bi * BLOCK + BLOCK / 2, bj * BLOCK + BLOCK / 2);
                let centre = world(((q - anchor.0) as f32, (r - anchor.1) as f32));
                for k in 0..=l {
                    if left[k] == 0 {
                        continue;
                    }
                    let finer = &now[k];
                    let step = 0.5 * BLOCK as f32 * finer.width();
                    // A block reaches no further from its centre than its
                    // side, and a mark lands within a finer block of it.
                    let aside = block + 2.0 * step;
                    let far = read.min(reach).min(2.0 * SIDE as f32 * finer.width()) + aside;
                    for bearing in bearings {
                        let mut along = -aside;
                        while along <= far {
                            let mut across = -aside;
                            while across <= aside {
                                let at = (centre.0 - bearing.0 * along - bearing.1 * across, centre.1 - bearing.1 * along + bearing.0 * across);
                                if let Some((i, j)) = finer.cell(anchor, at) {
                                    let marked = &mut due[k][(j / BLOCK) * BLOCKS + i / BLOCK];
                                    left[k] -= usize::from(!*marked);
                                    *marked = true;
                                }
                                across += step;
                            }
                            along += step;
                        }
                    }
                }
            }
        }
    }
    due
}

/// Looks over every block that is `due`, writing into `found` the horizon
/// of each of its cells and leaving every other cell's as it was: for each
/// of `bearings`, a unit way over the ground, the tangent of how high the
/// ground stands against the sky that way, nothing where it stands no
/// higher than the cell and never more than [`STEEPEST`]. Ground lower
/// than `least` against the sky is not looked for: a sun never cast from
/// under that is never behind it. A cell of unknown height has none.
/// `found` holds a level's cells as its ground does, and a level of the
/// wrong length is made anew, with no horizon anywhere.
pub fn horizons(ground: &[Level; LEVELS], bearings: [(f32, f32); WAYS], least: f32, due: &Due, found: &mut [Vec<[f32; WAYS]>; LEVELS]) {
    let top = ground.iter().flat_map(|level| &level.heights).copied().filter(|h| !h.is_nan()).fold(f32::NEG_INFINITY, f32::max);
    for k in 0..LEVELS {
        if found[k].len() != SIDE * SIDE {
            found[k] = vec![[0.0; WAYS]; SIDE * SIDE];
        }
        let level = &ground[k];
        let anchor = level.tile(0, 0);
        for (block, _) in due[k].iter().enumerate().filter(|(_, due)| **due) {
            let (bi, bj) = (block % BLOCKS * BLOCK, block / BLOCKS * BLOCK);
            for j in bj..bj + BLOCK {
                for i in bi..bi + BLOCK {
                    let own = level.heights[j * SIDE + i];
                    found[k][j * SIDE + i] = if own.is_nan() {
                        [0.0; WAYS]
                    } else {
                        let from = world(((i as i32 * level.scale) as f32, (j as i32 * level.scale) as f32));
                        bearings.map(|bearing| stands(ground, k, anchor, from, own, bearing, least, top))
                    };
                }
            }
        }
    }
}

/// What was `found` of the ground `before`, placed as `now` lies: a cell
/// that is in both keeps its horizon, wherever a level's square has moved,
/// and a cell new to a square has none.
pub fn placed(found: [&[[f32; WAYS]]; LEVELS], before: &[Level; LEVELS], now: &[Level; LEVELS]) -> [Vec<[f32; WAYS]>; LEVELS] {
    std::array::from_fn(|k| {
        let shift = (now[k].origin.0 - before[k].origin.0, now[k].origin.1 - before[k].origin.1);
        if shift == (0, 0) || found[k].len() != SIDE * SIDE {
            return found[k].to_vec();
        }
        let on = |x: i32| (0..SIDE as i32).contains(&x);
        (0..SIDE * SIDE)
            .map(|c| {
                let (i, j) = ((c % SIDE) as i32 + shift.0, (c / SIDE) as i32 + shift.1);
                if on(i) && on(j) { found[k][j as usize * SIDE + i as usize] } else { [0.0; WAYS] }
            })
            .collect()
    })
}

/// How high the ground stands against the sky from a place of height
/// `own`, `from` world units from the tile `anchor`, looking along
/// `bearing` from level `k` outward.
#[allow(clippy::too_many_arguments)]
fn stands(ground: &[Level; LEVELS], k: usize, anchor: (i32, i32), from: (f32, f32), own: f32, bearing: (f32, f32), least: f32, top: f32) -> f32 {
    let (mut best, mut reads, mut far) = (0.0f32, k, ground[k].step());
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
            far += ground[reads].step().max(LENGTHENS * far);
            continue;
        };
        best = best.max((height - own) / far);
        far += ground[reads].step().max(LENGTHENS * far);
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

    /// Every horizon of the ground.
    fn looked(ground: &[Level; LEVELS], bearings: [(f32, f32); WAYS], least: f32) -> [Vec<[f32; WAYS]>; LEVELS] {
        let mut found = Default::default();
        horizons(ground, bearings, least, &all_due(), &mut found);
        found
    }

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
        let found = looked(&land(|_, _| 7.0), WAYS_EW, 0.0);
        assert!(found.iter().flatten().all(|h| *h == [0.0; WAYS]));
    }

    /// A ridge running north and south stands against the morning sky
    /// from the ground west of it and against the evening sky from the
    /// ground east of it, and higher the nearer the ground lies to it.
    #[test]
    fn a_ridge_stands_against_the_sky_on_the_side_it_is_seen_from() {
        let ridge = |x: f32, _: f32| 60.0 * (1.0 - (x / 40.0).abs()).max(0.0);
        let ground = land(ridge);
        let found = looked(&ground, WAYS_EW, 0.0);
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
        let found = looked(&ground, WAYS_EW, 0.0);
        let far = found[2][cell(&ground[2], -1200.0)];
        assert!(far[0] > 0.1 && far[0] < 0.2, "a 200-high ridge from 1200 off: {far:?}");
    }

    /// Ground too low against the sky to hide the lowest sun is not found.
    #[test]
    fn ground_under_the_lowest_sun_is_left_out() {
        let ground = land(|x: f32, _: f32| 20.0 * (1.0 - (x / 40.0).abs()).max(0.0));
        let found = looked(&ground, WAYS_EW, 0.25);
        assert_eq!(found[1][cell(&ground[1], -400.0)][0], 0.0);
    }

    /// The tiles' own level finds a ledge a coarser level's cells would
    /// smooth away, from the tile under it.
    #[test]
    fn the_tiles_see_a_ledge_beside_them() {
        let ground = land(|x: f32, _: f32| if x > 0.5 { 3.0 } else { 0.0 });
        let found = looked(&ground, WAYS_EW, 0.0);
        let under = found[0][cell(&ground[0], -1.5)];
        assert!(under[0] > 0.0 && under[3] == 0.0, "under the ledge: {under:?}");
    }

    /// A block not due keeps what was found of it, and one that is due is
    /// looked over again.
    #[test]
    fn a_block_not_due_keeps_its_horizon() {
        let ground = land(|x, _| x.max(0.0));
        let mut found = looked(&ground, WAYS_EW, 0.0);
        let was = found.clone();
        found[0][0] = [9.0; WAYS];
        found[1][0] = [9.0; WAYS];
        let mut due: Due = std::array::from_fn(|_| vec![false; BLOCKS * BLOCKS]);
        due[0][0] = true;
        horizons(&ground, WAYS_EW, 0.0, &due, &mut found);
        assert_eq!(found[0][0], was[0][0], "the block due is looked over");
        assert_eq!(found[1][0], [9.0; WAYS], "the level not due is left");
    }

    /// Ground as it was is due nowhere. A tile changed is due in its own
    /// block and the blocks a look reads it from, down the sun's ways, a
    /// few of the level's and none of a coarser level's; a coarser cell
    /// changed is due at its own level and under it at the finer ones.
    #[test]
    fn ground_is_due_where_it_changed_and_where_it_is_read_from() {
        let before = land(|_, _| 7.0);
        let none = due(&before, &before.clone(), WAYS_EW, 0.0);
        assert!(none.iter().flatten().all(|due| !due));

        let middle = SIDE / 2 + BLOCK / 2;
        let block = (middle / BLOCK) * BLOCKS + middle / BLOCK;
        let mut now = before.clone();
        now[0].heights[middle * SIDE + middle] = 30.0;
        let found = due(&before, &now, WAYS_EW, 0.0);
        let count = |k: usize| found[k].iter().filter(|due| **due).count();
        assert!(found[0][block], "the tile's own block");
        // Looking east from the west of it reads it, and west from the east.
        let reads = (NEAR_CELLS as usize / BLOCK).max(1);
        assert!(found[0][block - reads] && found[0][block + reads], "the blocks either side along the sun's way");
        assert!(count(0) < BLOCKS * BLOCKS / 8, "{} of the tiles' blocks", count(0));
        assert_eq!((count(1), count(2), count(3)), (0, 0, 0), "a tile changes no coarser level");

        let mut now = before.clone();
        now[1].heights[middle * SIDE + middle] = 30.0;
        let found = due(&before, &now, WAYS_EW, 0.0);
        assert!(found[1][block], "the cell's own block");
        // Under that cell the tiles' level holds the tile at its centre.
        let (q, r) = now[1].tile(middle, middle);
        let (i, j) = ((q - now[0].origin.0) as usize, (r - now[0].origin.1) as usize);
        assert!(found[0][(j / BLOCK) * BLOCKS + i / BLOCK], "the tiles under it");
        assert!(found[2].iter().all(|due| !due));
    }

    /// A square moved keeps the horizons of the cells it still holds, each
    /// at its new place, and they are not due.
    #[test]
    fn a_moved_square_keeps_what_it_holds() {
        let shape = |x: f32, _: f32| 40.0 * (1.0 - (x / 60.0).abs()).max(0.0);
        let fill = |centre: (i32, i32)| -> [Level; LEVELS] {
            std::array::from_fn(|k| {
                let mut level = Level::about(3i32.pow(k as u32), centre);
                for j in 0..SIDE {
                    for i in 0..SIDE {
                        let (q, r) = level.tile(i, j);
                        let (x, z) = world((q as f32, r as f32));
                        level.heights[j * SIDE + i] = shape(x, z);
                    }
                }
                level
            })
        };
        let (before, now) = (fill((0, 0)), fill((BLOCK as i32, 0)));
        let found = looked(&before, WAYS_EW, 0.0);
        let kept = placed(found.each_ref().map(Vec::as_slice), &before, &now);
        let at = SIDE / 2 * SIDE + SIDE / 2;
        assert_eq!(kept[0][at], found[0][at + BLOCK], "a tile's horizon moves with its tile");
        let again = due(&before, &now, WAYS_EW, 0.0);
        assert!(!again[0][(SIDE / 2 / BLOCK) * BLOCKS + SIDE / 2 / BLOCK], "the middle of the square is not due");
        assert!(again[0].iter().any(|due| *due), "the ground new to the square is");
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

    /// How long every level takes over rough ground. Run with
    /// `cargo test -p common --release horizon -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn timing() {
        let rough = |x: f32, z: f32| 80.0 * ((x * 0.004).sin() * (z * 0.003).cos()) + 30.0 * ((x * 0.021).cos() * (z * 0.017).sin()) + 250.0 * (-((x - 900.0).powi(2) + z * z) / 400_000.0).exp();
        let ground = land(rough);
        for least in [0.0, 14f32.to_radians().tan()] {
            let began = std::time::Instant::now();
            let found = looked(&ground, bearings(0.3), least);
            let shaded = found.iter().flatten().filter(|h| h[0] > 14f32.to_radians().tan()).count();
            println!("least {least:.3}: {:?} for {} cells, {shaded} in morning shade at the lowest sun", began.elapsed(), LEVELS * SIDE * SIDE);
        }
    }
}
