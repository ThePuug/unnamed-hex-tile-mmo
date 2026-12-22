//! The world as it is read: a tile at a time, each the ground of the
//! island it lies on and what stands there.

use std::sync::Arc;

use dashmap::DashMap;

use common::den::Site;
use common::grid::{Floor, Ground, Water};
use common::{Cover, HexLattice, Rock};

use crate::exact::Exact;
use crate::island::{self, Cloud, Island, Spot, ISLAND_CELL};
use crate::CellId;

/// A tile of the world.
#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    /// Its ground, open to the sky: the sea's floor where the sea lies.
    pub ground: Ground,
    /// The tiles under it in its column, highest first.
    pub under: Vec<Floor>,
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
///
/// An island is solved from its cloud, and the world's clouds are the
/// server's: it draws each from the seed, holds any it was given in its
/// place ([`World::set`]), and sends them. A world that is [`World::given`]
/// its clouds draws none: it holds what it was sent and knows nothing of
/// an island until then.
pub struct World {
    seed: u64,
    lattice: HexLattice,
    drawn: bool,
    clouds: DashMap<CellId, Cloud>,
    islands: DashMap<CellId, Arc<Island>>,
    tiles: DashMap<(i32, i32), Tile>,
}

impl World {
    /// The world under `seed`, drawing its own clouds.
    pub fn new(seed: u64) -> Self {
        World { drawn: true, ..Self::given(seed) }
    }

    /// The world under `seed` as one holds it who is sent its clouds.
    pub fn given(seed: u64) -> Self {
        World { seed, lattice: HexLattice::new(ISLAND_CELL), drawn: false, clouds: DashMap::new(), islands: DashMap::new(), tiles: DashMap::new() }
    }

    pub fn seed(&self) -> u64 {
        self.seed
    }

    /// The cloud of the island seated in `cell`: the one held, else, in a
    /// world that draws its own, the one drawn. None where the cell is
    /// open sea, or where this world was not given it.
    pub fn cloud(&self, cell: CellId) -> Option<Cloud> {
        match self.clouds.get(&cell) {
            Some(held) => Some(held.clone()),
            None if self.drawn => Cloud::drawn(&self.lattice, cell, self.seed),
            None => None,
        }
    }

    /// Holds `cloud` as its cell's from now on, and says whether that
    /// changes the island there: every tile read of it before is let go.
    pub fn set(&self, cloud: Cloud) -> bool {
        let cell = cloud.cell;
        if self.cloud(cell).as_ref() == Some(&cloud) {
            self.clouds.insert(cell, cloud);
            return false;
        }
        self.clouds.insert(cell, cloud);
        self.islands.remove(&cell);
        self.tiles.clear();
        true
    }

    /// The cells within `rings` of the one the tile at (q, r) lies in
    /// that seat an island: those whose clouds one standing there is
    /// sent.
    pub fn cells_about(&self, q: i32, r: i32, rings: u32) -> Vec<CellId> {
        let cells = self.lattice.cells_within_distance(self.lattice.cell_id(q, r), rings);
        cells.into_iter().filter(|&cell| !island::seat_of(&self.lattice, cell, self.seed).1).collect()
    }

    /// The island seated in `cell`, solved from its cloud: none where
    /// [`World::cloud`] gives none.
    pub fn island(&self, cell: CellId) -> Option<Arc<Island>> {
        if let Some(held) = self.islands.get(&cell) {
            return Some(held.clone());
        }
        let island = Arc::new(Island::solve(self.cloud(cell)?));
        if self.islands.len() >= ISLANDS {
            self.islands.clear();
        }
        self.islands.insert(cell, island.clone());
        Some(island)
    }

    /// The cell whose island the tile at (q, r) is the ground of: the
    /// one whose seat is nearest where the tile is bent to, of the
    /// tile's own cell and the six beside it. None where that seat is
    /// open sea.
    pub fn cell_of(&self, q: i32, r: i32) -> Option<CellId> {
        let (x, y) = island::bent_tile(q, r, self.seed);
        let own = self.lattice.cell_id(q, r);
        let seats = std::iter::once(own).chain(self.lattice.neighbor_cells(own)).map(|cell| (cell, island::seat_of(&self.lattice, cell, self.seed)));
        let far = |((sx, sy), _): ((f64, f64), bool)| (sx - x).span(sy - y);
        let (cell, (_, sunk)) = seats.min_by(|a, b| far(a.1).total_cmp(&far(b.1)))?;
        (!sunk).then_some(cell)
    }

    /// How many islands are held solved, and how many tiles read.
    pub fn held(&self) -> (usize, usize) {
        (self.islands.len(), self.tiles.len())
    }

    /// The tile at (q, r), in a world that draws its own clouds.
    pub fn tile(&self, q: i32, r: i32) -> Tile {
        self.known(q, r).expect("a world that draws its clouds holds every island")
    }

    /// The tile at (q, r), none where it is an island's whose cloud this
    /// world does not hold.
    pub fn known(&self, q: i32, r: i32) -> Option<Tile> {
        if let Some(tile) = self.tiles.get(&(q, r)) {
            return Some(tile.clone());
        }
        let sea = |ground: Ground| Tile { ground, under: Vec::new(), water: Some(SEA), cover: Cover::NONE, den: None, road: false, rock: None };
        let tile = match self.cell_of(q, r) {
            None => sea(Ground::level(island::SEA_FLOOR as i32)),
            Some(cell) => {
                let island = self.island(cell)?;
                let column = island.at(q, r);
                let (ground, water) = lies(&column.top);
                if column.top.sea() {
                    sea(ground)
                } else {
                    Tile {
                        ground,
                        under: column.under.iter().map(|floor| (lies(&floor.spot), through(floor.roof, floor.lid))).map(|((ground, water), roof)| Floor { ground, roof, water }).collect(),
                        water,
                        cover: island.cover_at(q, r, &column.top),
                        den: island.den_at(q, r),
                        road: column.top.road,
                        rock: Some(island.rock_at(column.top.level)),
                    }
                }
            }
        };
        if self.tiles.len() >= TILES {
            self.tiles.clear();
        }
        self.tiles.insert((q, r), tile.clone());
        Some(tile)
    }
}

/// The sea's water, the same everywhere.
const SEA: Water = Water::still(Ground::level(0));

/// The ground of a tile of an island and the water over it, the sea's
/// where it is the sea's floor.
fn lies(spot: &Spot) -> (Ground, Option<Water>) {
    if spot.sea() {
        return (Ground::level(spot.level), Some(SEA));
    }
    (through(spot.level, spot.surface), spot.water.map(|(level, surface, run)| Water::running(through(level, surface), run)))
}

/// Ground at level `z` whose surface runs through `fine`, held to within
/// the half level about `z` that rounds to it.
fn through(z: i32, fine: f64) -> Ground {
    let steps = if fine.is_finite() { ((fine - z as f64) * Ground::FINE).round() } else { 0.0 };
    Ground { z, fine: steps.clamp(-128.0, 127.0) as i8 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::island::REACH;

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
    /// is rock, but where a lake lies over it.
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
                        if world.tile(q, r).water.is_some() {
                            continue;
                        }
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

    /// The world is the same world on every machine: every tile of a few
    /// islands, everything each holds, comes to one number an island. A
    /// change to how the world is solved changes them, and is set here
    /// again; a machine that gives another number solves another world,
    /// and its players would stand on ground the server has not. The
    /// islands are read whole, since a change may move a few tiles of one.
    #[test]
    fn the_world_has_one_fingerprint() {
        let world = World::new(crate::WORLD_SEED);
        let print = |cell: CellId| {
            let (q, r) = world.island(cell).expect("an island").centre;
            let mut print = 0xcbf29ce484222325u64;
            for dq in -REACH..=REACH {
                for dr in (-REACH).max(-REACH - dq)..=REACH.min(REACH - dq) {
                    // A tile holds whole numbers alone, so what it prints
                    // as is all of it.
                    for byte in format!("{:?}", world.tile(q + dq, r + dr)).bytes() {
                        print = (print ^ byte as u64).wrapping_mul(0x100000001b3);
                    }
                }
            }
            print
        };
        let prints = std::thread::scope(|scope| FINGERPRINTS.map(|(cell, _)| (cell, scope.spawn(move || print(cell)))).map(|(cell, print)| (cell, print.join().expect("read"))));
        assert_eq!(prints, FINGERPRINTS, "the world's fingerprints are {:?}", prints.map(|(cell, print)| format!("{cell:?} {print:#018x}")));
    }

    /// One who is sent a world's clouds holds that world: nothing of an
    /// island until its cloud comes, then every tile as the sender has it,
    /// and a cloud changed is another island at once.
    #[test]
    fn a_world_given_its_clouds_is_the_same_world() {
        let (drawn, given) = (World::new(crate::WORLD_SEED), World::given(crate::WORLD_SEED));
        let cell = [(0, 0), (1, 0), (-3, 2)].into_iter().find(|&cell| drawn.cloud(cell).is_some()).expect("an island");
        let island = drawn.island(cell).expect("drawn");
        let (q, r) = island.centre;
        assert_eq!(given.known(q, r), None, "known before its cloud came");
        assert!(given.set(drawn.cloud(cell).expect("drawn")));
        for (dq, dr) in [(0, 0), (40, -20), (-90, 30), (10, 120)] {
            assert_eq!(given.known(q + dq, r + dr), Some(drawn.tile(q + dq, r + dr)));
        }
        let mut cloud = drawn.cloud(cell).expect("drawn");
        cloud.points[0].z += 30.0;
        let (px, py) = crate::world_to_hex(cloud.points[0].x, cloud.points[0].y);
        let before = given.known(q + px, r + py);
        assert!(given.set(cloud.clone()) && !given.set(cloud));
        assert_ne!(given.known(q + px, r + py), before, "the point raised and the ground as it was");
    }

    /// The islands the world is known by, and what each comes to. A way
    /// spans the sea on the last.
    const FINGERPRINTS: [(CellId, u64); 3] = [((0, 0), 0x369e0ebd83acdc09), ((1, 2), 0x6e25f3f34b79b303), ((-14, 3), 0x190d5d090799d042)];
}
