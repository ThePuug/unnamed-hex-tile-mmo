//! The world as it is read: a tile at a time, each the ground of the
//! island it lies on and what stands there.

use std::sync::Arc;

use dashmap::DashMap;

use common::den::Site;
use common::grid::{Ground, Water};
use common::{Cover, HexLattice, Rock};

use crate::island::{self, Island, ISLAND_CELL};
use crate::CellId;

/// A tile of the world.
#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    /// Its ground, open to the sky: the sea's floor where the sea lies.
    pub ground: Ground,
    /// The tiles under it in its column, highest first: each its ground
    /// and the level the rock over it begins at.
    pub under: Vec<(Ground, i32)>,
    /// The water over it: the sea's, over ground below nought, a river's
    /// or a lake's.
    pub water: Option<Water>,
    /// What stands in its slots.
    pub cover: Cover,
    /// The den site it is, where it is one.
    pub den: Option<Site>,
    /// Whether a way runs over it.
    pub road: bool,
    /// The rock at its surface, none under the sea.
    pub rock: Option<Rock>,
}

/// How many solved islands and how many tiles a world holds before it
/// lets them all go.
const ISLANDS: usize = 64;
const TILES: usize = 1 << 17;

/// The world under a seed. Every read is the same whatever was read
/// before it: islands are solved as they are first asked for and kept a
/// while, and a tile read again is the same tile.
pub struct World {
    seed: u64,
    lattice: HexLattice,
    islands: DashMap<CellId, Option<Arc<Island>>>,
    tiles: DashMap<(i32, i32), Tile>,
}

impl World {
    pub fn new(seed: u64) -> Self {
        World { seed, lattice: HexLattice::new(ISLAND_CELL), islands: DashMap::new(), tiles: DashMap::new() }
    }

    /// The island seated in `cell`, none where the cell is open sea.
    pub fn island(&self, cell: CellId) -> Option<Arc<Island>> {
        if let Some(held) = self.islands.get(&cell) {
            return held.clone();
        }
        let island = Island::of(&self.lattice, cell, self.seed).map(Arc::new);
        if self.islands.len() >= ISLANDS {
            self.islands.clear();
        }
        self.islands.insert(cell, island.clone());
        island
    }

    /// The cell whose island the tile at (q, r) is the ground of: the
    /// one whose seat is nearest where the tile is bent to, of the
    /// tile's own cell and the six beside it. None where that seat is
    /// open sea.
    pub fn cell_of(&self, q: i32, r: i32) -> Option<CellId> {
        let (x, y) = island::bent_tile(q, r, self.seed);
        let own = self.lattice.cell_id(q, r);
        let seats = std::iter::once(own).chain(self.lattice.neighbor_cells(own)).map(|cell| (cell, island::seat_of(&self.lattice, cell, self.seed)));
        let far = |((sx, sy), _): ((f64, f64), bool)| (sx - x).hypot(sy - y);
        let (cell, (_, sunk)) = seats.min_by(|a, b| far(a.1).total_cmp(&far(b.1)))?;
        (!sunk).then_some(cell)
    }

    /// How many islands are held solved, and how many tiles read.
    pub fn held(&self) -> (usize, usize) {
        (self.islands.len(), self.tiles.len())
    }

    /// The tile at (q, r).
    pub fn tile(&self, q: i32, r: i32) -> Tile {
        if let Some(tile) = self.tiles.get(&(q, r)) {
            return tile.clone();
        }
        let sea = |level: i32| Tile { ground: Ground::level(level), under: Vec::new(), water: Some(Water::still(Ground::level(0))), cover: Cover::NONE, den: None, road: false, rock: None };
        let tile = match self.cell_of(q, r).and_then(|cell| self.island(cell)) {
            None => sea(island::SEA_FLOOR as i32),
            Some(island) => {
                let spot = island.at(q, r);
                if spot.sea() {
                    sea(spot.level)
                } else {
                    let mut under: Vec<(Ground, i32)> = spot.under.iter().map(|&(floor, roof)| (through(floor.round() as i32, floor), roof)).collect();
                    under.sort_unstable_by(|a, b| b.0.z.cmp(&a.0.z));
                    Tile {
                        ground: through(spot.level, spot.surface),
                        under,
                        water: spot.water.map(|(level, surface, run)| Water::running(through(level, surface), run)),
                        cover: island.cover_at(q, r, &spot),
                        den: island.den_at(q, r),
                        road: spot.road,
                        rock: Some(island.rock_at(spot.level)),
                    }
                }
            }
        };
        if self.tiles.len() >= TILES {
            self.tiles.clear();
        }
        self.tiles.insert((q, r), tile.clone());
        tile
    }
}

/// Ground at level `z` whose surface runs through `fine`, held to within
/// the half level about `z` that rounds to it.
fn through(z: i32, fine: f64) -> Ground {
    let steps = if fine.is_finite() { ((fine - z as f64) * Ground::FINE).round() } else { 0.0 };
    Ground { z, fine: steps.clamp(-128.0, 127.0) as i8 }
}

impl common::summary::SummarySource for World {
    fn sample(&self, q: i32, r: i32) -> Option<common::summary::TileSample> {
        let tile = self.tile(q, r);
        Some(common::summary::TileSample { z: tile.ground.z, water: tile.water.map(|water| water.surface.z), cover: tile.cover })
    }

    fn cell(&self, r: u32, sq: i32, sr: i32) -> Option<(Ground, u16)> {
        if common::summary::scale(r) < 3 {
            return None;
        }
        let (cq, cr) = common::summary::center_tile(r, sq, sr);
        let parts = common::summary::part_offsets(r).map(|(dq, dr)| self.sample(cq + dq, cr + dr).expect("every tile is read"));
        let (z, wet) = common::summary::ground_of(&parts);
        Some((Ground::level(z), wet))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two worlds under one seed give the same tiles, whatever order they
    /// are asked in.
    #[test]
    fn a_world_reads_the_same_in_any_order() {
        let (a, b) = (World::new(crate::WORLD_SEED), World::new(crate::WORLD_SEED));
        let tiles: Vec<(i32, i32)> = (-400..=400).step_by(37).flat_map(|q| (-400..=400).step_by(41).map(move |r| (q, r))).collect();
        for &(q, r) in tiles.iter().rev() {
            b.tile(q, r);
        }
        for &(q, r) in &tiles {
            assert_eq!(a.tile(q, r), b.tile(q, r), "at ({q}, {r})");
        }
    }

    /// Every island has dens and a crag, each found on its own tile: a
    /// den's site names its island and its number, and a crag's middle
    /// is rock.
    #[test]
    fn dens_and_crags_stand_where_their_points_do() {
        let world = World::new(crate::WORLD_SEED);
        let (mut dens, mut crags) = (0, 0);
        for cell in [(0, 0), (1, 0), (-3, 2), (7, -5)] {
            let Some(island) = world.island(cell) else { continue };
            let mut nth = 0;
            for p in &island.cloud.points {
                let (dq, dr) = crate::world_to_hex(p.x, p.y);
                let (q, r) = (island.centre.0 + dq, island.centre.1 + dr);
                match p.kind {
                    island::Kind::Den => {
                        assert_eq!(world.tile(q, r).den.map(|site| (site.colony, site.nth)), Some((cell, nth)), "the den at ({q}, {r})");
                        (nth, dens) = (nth + 1, dens + 1);
                    }
                    island::Kind::Crag => {
                        let stones = (-6..=6).flat_map(|dq| (-6..=6).map(move |dr| (dq, dr))).filter(|&(dq, dr)| !world.tile(q + dq, r + dr).cover.is_empty()).count();
                        assert!(stones > 0, "no stone at the crag at ({q}, {r})");
                        crags += 1;
                    }
                    _ => {}
                }
            }
        }
        assert!(dens > 0 && crags > 0, "{dens} dens and {crags} crags");
    }
}
