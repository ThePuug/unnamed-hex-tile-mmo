//! The world as it is read: a tile at a time, each the ground of the
//! island it lies on and what stands there.

use std::sync::Arc;

use dashmap::DashMap;

use common::corner::{parted, Bend, Bends, CORNER_NEIGHBOURS};
use common::den::Habitat;
use common::exact::Exact;
use common::grid::{Floor, Ground, Water};
use common::shaping::Shaping;
use common::throw::Bounds;
use common::{Biome, Cover, HexLattice, Rock};

use crate::bridge::{self, Crossing};
use crate::continent::{self, Continent};
use crate::island::{self, Cloud, Island, Kind, Spot, ISLAND_CELL};
use crate::CellId;

/// A tile of the world.
#[derive(Clone, Debug, PartialEq)]
pub struct Tile {
    /// Its ground, open to the sky: the sea's floor where the sea lies.
    pub ground: Ground,
    /// The tiles under it in its column, highest first, each with what stands
    /// in its slots.
    pub under: Vec<(Floor, Cover)>,
    /// The water over it: the sea's, over ground below nought, a river's
    /// or a lake's.
    pub water: Option<Water>,
    /// What stands in its slots.
    pub cover: Cover,
    /// Whether a way runs over its ground.
    pub road: bool,
    /// The levels of those under it a way runs over.
    pub ways_under: Vec<i32>,
    /// The levels of those under it that are hollowed out of the rock, a tunnel's and
    /// a hall's, and not the ground a brow juts over.
    pub bored: Vec<i32>,
    /// The rock at its surface, none under the sea.
    pub rock: Option<Rock>,
}

/// How many solved islands, how many tiles and how many of what else it works
/// out a world holds before it lets them all go.
const ISLANDS: usize = 64;
const CONTINENTS: usize = 256;
const CLOUDS: usize = 1024;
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
    /// What the bouncers are laid by in the clouds this world draws.
    bounds: Bounds,
    /// What those clouds are drawn by.
    shaping: Shaping,
    /// Where the islands lie, by the region of cells each continent is of.
    continents: DashMap<CellId, Arc<Continent>>,
    clouds: DashMap<CellId, Cloud>,
    /// The clouds this world drew itself, kept a while: every player who comes
    /// near an island is sent its own.
    drew: DashMap<CellId, Cloud>,
    islands: DashMap<CellId, Arc<Island>>,
    tiles: DashMap<(i32, i32), Tile>,
    /// The corners read that a cliff goes by, each by the tile whose east
    /// one, or else west one, it is.
    bends: DashMap<((i32, i32), bool), Bend>,
    /// How high each crossing asked after stands, by its islands' cells.
    crossings: DashMap<[CellId; 2], f64>,
}

impl World {
    /// The world under `seed`, drawing its own clouds.
    pub fn new(seed: u64) -> Self {
        World { drawn: true, ..Self::given(seed) }
    }

    /// The world under `seed` as one holds it who is sent its clouds.
    pub fn given(seed: u64) -> Self {
        World { seed, lattice: HexLattice::new(ISLAND_CELL), drawn: false, bounds: Bounds::default(), shaping: Shaping::default(), continents: DashMap::new(), clouds: DashMap::new(), drew: DashMap::new(), islands: DashMap::new(), tiles: DashMap::new(), bends: DashMap::new(), crossings: DashMap::new() }
    }

    /// The same world, its bouncers laid by `bounds`.
    pub fn bouncing(self, bounds: Bounds) -> Self {
        World { bounds, ..self }
    }

    /// The same world, its islands drawn by `shaping`.
    pub fn shaped(self, shaping: Shaping) -> Self {
        World { shaping, ..self }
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
            None if self.drawn => self.draw(cell),
            None => None,
        }
    }

    fn draw(&self, cell: CellId) -> Option<Cloud> {
        if let Some(drew) = self.drew.get(&cell) {
            return Some(drew.clone());
        }
        let cloud = Cloud::drawn(&self.continent(cell), cell, self.seed, &self.shaping).map(|cloud| Cloud { bounds: self.bounds, ..cloud })?;
        if self.drew.len() >= CLOUDS {
            self.drew.clear();
        }
        self.drew.insert(cell, cloud.clone());
        Some(cloud)
    }

    /// The biome of the island seated in `cell`: none where [`World::cloud`] gives
    /// none.
    pub fn biome(&self, cell: CellId) -> Option<Biome> {
        match self.clouds.get(&cell) {
            Some(held) => Some(held.biome),
            None => self.cloud(cell).map(|cloud| cloud.biome),
        }
    }

    /// Holds `cloud` as its cell's from now on, and says whether that
    /// changes an island there was: every tile read before is then let go.
    /// Nothing is read of an island before its cloud is held, so the first
    /// to come changes none.
    pub fn set(&self, cloud: Cloud) -> bool {
        let cell = cloud.cell;
        let changed = self.cloud(cell).is_some_and(|was| was != cloud);
        self.clouds.insert(cell, cloud);
        if changed {
            self.islands.remove(&cell);
            self.tiles.clear();
            self.bends.clear();
            self.crossings.clear();
        }
        changed
    }

    /// The crossings of the continent whose region the tile at (q, r) lies in, but those whose
    /// islands' clouds this world does not hold: how high one stands is theirs to say.
    pub fn crossings(&self, q: i32, r: i32) -> Vec<Crossing> {
        let continent = self.continent(self.lattice.cell_id(q, r));
        continent.crossings.iter().filter_map(|lands| self.crosses(&continent, lands)).collect()
    }

    /// The crossing between the islands of two cells: none where there is none any more.
    pub fn crossing(&self, of: [CellId; 2]) -> Option<Crossing> {
        let (q, r) = self.lattice.cell_center(of[0]);
        self.crossings(q, r).into_iter().find(|crossing| crossing.of == of)
    }

    /// The first crossing whose line the tile at (q, r) may lie within `far` tiles of that `found`
    /// finds something of.
    pub(crate) fn crossed_by<T>(&self, (q, r): (i32, i32), far: f64, found: impl Fn(Crossing) -> Option<T>) -> Option<T> {
        let continent = self.continent(self.lattice.cell_id(q, r));
        let at = crate::hex_to_world(q, r);
        continent.crossings.iter().filter(|lands| lands.near(at, far)).find_map(|lands| found(self.crosses(&continent, lands)?))
    }

    fn crosses(&self, continent: &Continent, lands: &continent::Lands) -> Option<Crossing> {
        let of = lands.of.map(|k| continent.isles[k].cell);
        if let Some(height) = self.crossings.get(&of) {
            return Some(Crossing { of, ends: lands.ends, height: *height });
        }
        let height = (0..2).find_map(|k| {
            let cloud = self.cloud(of[k])?;
            cloud.points.iter().find(|point| point.kind == Kind::Crossing && (point.x, point.y) == lands.at[k]).map(|point| point.z)
        })?;
        self.crossings.insert(of, height);
        Some(Crossing { of, ends: lands.ends, height })
    }

    /// The continent whose region `cell` is of.
    fn continent(&self, cell: CellId) -> Arc<Continent> {
        let region = continent::region(cell);
        if let Some(held) = self.continents.get(&region) {
            return held.clone();
        }
        let continent = Arc::new(Continent::of(&self.lattice, region, self.seed));
        if self.continents.len() >= CONTINENTS {
            self.continents.clear();
        }
        self.continents.insert(region, continent.clone());
        continent
    }

    /// The cell the tile at (q, r) lies in, whatever island it is the ground of.
    pub fn cell_at(&self, q: i32, r: i32) -> CellId {
        self.lattice.cell_id(q, r)
    }

    /// The cells of the islands whose middles lie within `rings` cells of the tile at (q, r), and
    /// half of one more: those whose clouds one standing there is sent. An island lies off its
    /// cell, toward its continent's middle, by less than two.
    pub fn cells_about(&self, q: i32, r: i32, rings: u32) -> Vec<CellId> {
        let reach = (rings as f64 + 0.5) * (self.lattice.tiles_per_cell() as f64).sqrt();
        let near = |cell: &CellId| {
            let continent = self.continent(*cell);
            continent.isle(*cell).is_some_and(|k| {
                let (cq, cr) = continent.isles[k].centre;
                let (x, y) = crate::hex_to_world(cq - q, cr - r);
                x.span(y) <= reach
            })
        };
        self.lattice.cells_within_distance(self.lattice.cell_id(q, r), rings + 2).into_iter().filter(near).collect()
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

    /// The cell whose island the tile at (q, r) is the ground of, or the shallows: none
    /// out at sea.
    pub fn cell_of(&self, q: i32, r: i32) -> Option<CellId> {
        self.continent(self.lattice.cell_id(q, r)).at(crate::hex_to_world(q, r)).map(|isle| isle.cell)
    }

    /// What the ground at (q, r) is to what might den there, none in open
    /// sea and where the island is one whose cloud this world does not
    /// hold.
    pub fn habitat(&self, q: i32, r: i32) -> Option<Habitat> {
        Some(self.island(self.cell_of(q, r)?)?.habitat(q, r))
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
        let sea = |ground: Ground| Tile { ground, under: Vec::new(), water: Some(SEA), cover: Cover::NONE, road: false, ways_under: Vec::new(), bored: Vec::new(), rock: None };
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
                        under: column.under.iter().map(|floor| {
                            let (ground, water) = lies(&floor.spot);
                            (Floor { ground, roof: through(floor.roof, floor.lid), water }, island.cover_under(q, r, floor))
                        }).collect(),
                        water,
                        cover: island.cover_at(q, r, &column.top),
                        road: column.top.road,
                        ways_under: column.under.iter().filter(|floor| floor.spot.road).map(|floor| floor.spot.level).collect(),
                        bored: column.under.iter().filter(|floor| floor.bored).map(|floor| floor.spot.level).collect(),
                        rock: Some(island.rock()),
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

    /// Where the corners of the tile at (q, r) stand off its hexagon's,
    /// on the lines of the cliffs that go by it ([`Island::bend`]), and on the
    /// edges of the deck a bridge may have there ([`World::deck`]), built or
    /// not: each
    /// corner one place, whichever of its three tiles it is read from. A
    /// cliff is an island's own, so none stands off where the three are
    /// not one island's, or where this world does not hold it.
    pub fn bends(&self, q: i32, r: i32) -> Bends {
        // Each corner is the east or the west one of just one tile, and
        // is kept as that tile has it: that tile, which of the two, and
        // which of the three about it this one is, counted round.
        const WHOSE: [((i32, i32), usize, usize); 6] = [((1, -1), WEST, 2), ((0, 0), EAST, 0), ((1, 0), WEST, 1), ((-1, 1), EAST, 2), ((0, 0), WEST, 0), ((-1, 0), EAST, 1)];
        Bends(WHOSE.map(|((dq, dr), corner, nth)| self.bend((q + dq, r + dr), corner).from_each()[nth]))
    }

    /// The east or the west corner of a tile, as the tile has it.
    fn bend(&self, tile: (i32, i32), corner: usize) -> Bend {
        let about = [(0, 0), CORNER_NEIGHBOURS[corner][0], CORNER_NEIGHBOURS[corner][1]].map(|(dq, dr)| (tile.0 + dq, tile.1 + dr));
        let level = |(q, r): (i32, i32)| self.tiles.get(&(q, r)).map(|tile| tile.ground.z).or_else(|| self.known(q, r).map(|tile| tile.ground.z));
        let [Some(a), Some(b), Some(c)] = about.map(level) else { return Bend::default() };
        if parted([a, b, c]).is_none() {
            return self.edged(about);
        }
        let key = (tile, corner == EAST);
        if let Some(bend) = self.bends.get(&key) {
            return *bend;
        }
        let bend = match about.map(|(q, r)| self.cell_of(q, r)) {
            [Some(cell), second, third] if second == Some(cell) && third == Some(cell) => self.island(cell).map_or(Bend::default(), |island| island.bend(about, [a, b, c])),
            _ => Bend::default(),
        };
        if self.bends.len() >= TILES {
            self.bends.clear();
        }
        self.bends.insert(key, bend);
        bend
    }

    /// Where the corner three tiles share stands off their hexagons' for the
    /// edge of a deck that goes by it, as the first of them has it: on that
    /// edge, or as near it as a corner slides, from the one of the three the
    /// edge parts from the other two.
    fn edged(&self, tiles: [(i32, i32); 3]) -> Bend {
        // The three lie a tile apart
        let on = |crossing: Crossing| tiles.iter().any(|&(q, r)| crossing.span_at(crate::hex_to_world(q, r)).is_some()).then_some(crossing);
        let Some(crossing) = self.crossed_by(tiles[0], bridge::WIDE / 2.0 + 1.0, on) else { return Bend::default() };
        let decked = tiles.map(|(q, r)| self.deck(q, r).is_some());
        let many = decked.iter().filter(|&&decked| decked).count();
        let Some(of) = decked.iter().position(|&decked| decked == (many == 1)).filter(|_| many % 3 != 0) else { return Bend::default() };
        let [(x, y), a, b] = [of, (of + 1) % 3, (of + 2) % 3].map(|k| crate::hex_to_world(tiles[k].0, tiles[k].1));
        let out = ((a.0 + b.0 - 2.0 * x) / 3.0, (a.1 + b.1 - 2.0 * y) / 3.0);
        // How much nearer its edge each radius further out from that one's middle is
        let short = |far: f64| crossing.short_of_edge((x + out.0 * far, y + out.1 * far));
        let nearer = short(1.0) - short(1.0 + f64::from(Bend::MOST));
        if nearer.abs() < 1e-6 {
            return Bend::default();
        }
        let steps = f64::from(Bend::STEPS);
        Bend::slid(of, (short(1.0) / nearer * steps).round().clamp(-steps, steps) as i32)
    }
}

/// A tile's corners east and west of its middle, as
/// [`CORNER_NEIGHBOURS`] counts them.
const EAST: usize = 1;
const WEST: usize = 4;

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
pub(crate) fn through(z: i32, fine: f64) -> Ground {
    let steps = if fine.is_finite() { ((fine - z as f64) * Ground::FINE).round() } else { 0.0 };
    Ground { z, fine: steps.clamp(-128.0, 127.0) as i8 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::island::REACH;
    use common::grid::walked;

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

    /// Every island has landings to live on and a crag, each on the tile
    /// its point names: the middle of a landing with ground of its own is bare, and a
    /// crag's is rock, but where a lake lies over it.
    #[test]
    fn landings_and_crags_lie_where_their_points_do() {
        let world = World::new(crate::WORLD_SEED);
        let (mut landings, mut crags) = (0, 0);
        for cell in [(0, 0), (1, 0), (-3, 2), (7, -5)] {
            let Some(island) = world.island(cell) else { continue };
            for p in island.points().iter().filter(|p| p.kind == island::Kind::Landing) {
                let (q, r) = island.cloud.tile_at(p.x, p.y);
                let tile = world.tile(q, r);
                if tile.water.is_some() {
                    continue;
                }
                assert!(p.wide >= 8.0 && tile.cover.is_empty(), "a landing {} wide at ({q}, {r}) holds {:?}", p.wide, tile.cover);
                assert!(world.habitat(q, r).is_some());
                landings += 1;
            }
            for p in island.cloud.points.iter().filter(|p| p.kind == island::Kind::Crag) {
                let (q, r) = island.cloud.tile_at(p.x, p.y);
                if world.tile(q, r).water.is_some() {
                    continue;
                }
                let stones = (-6..=6).flat_map(|dq| (-6..=6).map(move |dr| (dq, dr))).filter(|&(dq, dr)| !world.tile(q + dq, r + dr).cover.is_empty()).count();
                assert!(stones > 0, "no stone at the crag at ({q}, {r})");
                crags += 1;
            }
        }
        assert!(landings > 0 && crags > 0, "{landings} landings and {crags} crags");
    }

    /// A corner is bent at a cliff and nowhere else, is one place told
    /// from each of its tiles in any order, and is slid from the tile the
    /// cliff parts from the others.
    #[test]
    fn a_corner_is_bent_by_its_cliff_alone() {
        let (world, other) = (World::new(crate::WORLD_SEED), World::new(crate::WORLD_SEED));
        let island = world.island((0, 0)).expect("an island");
        let (cq, cr) = island.centre;
        let place = |(q, r): (i32, i32), corner: usize, bends: Bends| {
            let (dx, dy) = bends.corners()[corner];
            (1.5 * q as f64 + dx as f64, 3f64.sqrt() * (r as f64 + q as f64 / 2.0) + dy as f64)
        };
        let (mut bent, mut limits) = (0, 0);
        for (q, r) in (-60..60).flat_map(|q| (-60..60).map(move |r| (cq + q, cr + r))) {
            for (i, beside) in CORNER_NEIGHBOURS.into_iter().enumerate() {
                let bends = world.bends(q, r);
                let about = [(q, r), (q + beside[0].0, r + beside[0].1), (q + beside[1].0, r + beside[1].1)];
                let level = about.map(|(q, r)| world.tile(q, r).ground.z);
                assert!(parted(level).is_some() || bends.0[i] == Bend::default(), "({q}, {r}) bent at {i} with no cliff there: {level:?}");
                if bends.0[i] == Bend::default() {
                    continue;
                }
                bent += 1;
                let here = place((q, r), i, bends);
                for k in 1..3 {
                    let there = (0..6).map(|c| place(about[k], c, other.bends(about[k].0, about[k].1))).map(|(x, y)| (x - here.0).hypot(y - here.1)).fold(f64::INFINITY, f64::min);
                    assert!(there < 1e-4, "corner {i} of ({q}, {r}) is {there} off the same one of {:?}", about[k]);
                }
                let (of, by) = bends.0[i].told();
                if by.abs() == Bend::STEPS {
                    limits += 1;
                }
                assert_eq!(Some(of), parted(level), "({q}, {r}) at {i}");
            }
        }
        assert!(bent > 1000 && limits < bent * 3 / 4, "{bent} corners bent, {limits} as far as they slide");
    }

    /// Trees by a cliff stand on their own tile's ground, inside its bent
    /// outline: all but the odd one, where a corner slides no further.
    #[test]
    fn a_tree_by_a_cliff_does_not_hang_over_it() {
        let world = World::new(crate::WORLD_SEED);
        let centres = [(0, 0), (1, 0), (-3, 2)].into_iter().filter_map(|cell| Some(world.island(cell)?.centre));
        let (mut trees, mut hang) = (0, 0);
        for (q, r) in centres.flat_map(|(cq, cr)| (-130..130).flat_map(move |q| (-130..130).map(move |r| (cq + q, cr + r)))) {
            let tile = world.tile(q, r);
            if tile.cover.is_empty() || island::DIRECTIONS.iter().all(|(dq, dr)| walked(world.tile(q + dq, r + dr).ground.z, tile.ground.z)) {
                continue;
            }
            let corners = world.bends(q, r).corners();
            for (k, _) in tile.cover.filled().filter(|(_, growth)| *growth != common::Content::Brush) {
                let (dq, dr) = common::SITES[k];
                let (nx, nz) = (1.5 * dq as f64, 3f64.sqrt() * (dr as f64 + dq as f64 / 2.0));
                let sway = common::sway(q, r, k);
                let along = common::SLOT_SHARE + sway.along;
                let (x, z) = (nx * along - nz * sway.across, nz * along + nx * sway.across);
                let inside = |i: usize| {
                    let ((ax, az), (bx, bz)) = (corners[i], corners[(i + 1) % 6]);
                    (bx - ax) as f64 * (z - az as f64) - (bz - az) as f64 * (x - ax as f64) > 0.0
                };
                trees += 1;
                hang += !(0..6).all(inside) as u32;
            }
        }
        assert!(trees > 300 && hang * 100 < trees, "{hang} of {trees} trees by a cliff hang over it");
    }

    /// The world is the same world on every machine: every tile of a few
    /// islands, everything each holds and where its corners stand, comes
    /// to one number an island. A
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
                    for byte in format!("{:?}{:?}", world.tile(q + dq, r + dr), world.bends(q + dq, r + dr)).bytes() {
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
    /// kept as another's comes, and a cloud changed is another island at
    /// once.
    #[test]
    fn a_world_given_its_clouds_is_the_same_world() {
        let (drawn, given) = (World::new(crate::WORLD_SEED), World::given(crate::WORLD_SEED));
        let cell = [(0, 0), (1, 0), (-3, 2)].into_iter().find(|&cell| drawn.cloud(cell).is_some()).expect("an island");
        let island = drawn.island(cell).expect("drawn");
        let (q, r) = island.centre;
        assert_eq!(given.known(q, r), None, "known before its cloud came");
        assert!(!given.set(drawn.cloud(cell).expect("drawn")), "the first cloud to come changes no island");
        for (dq, dr) in [(0, 0), (40, -20), (-90, 30), (10, 120)] {
            assert_eq!(given.known(q + dq, r + dr), Some(drawn.tile(q + dq, r + dr)));
        }
        let held = given.held();
        let other = drawn.cells_about(q, r, 1).into_iter().find(|&other| other != cell).expect("an island beside it");
        assert!(!given.set(drawn.cloud(other).expect("drawn")));
        assert_eq!(given.held(), held, "another island's cloud let go of what was read");
        let mut cloud = drawn.cloud(cell).expect("drawn");
        cloud.points[0].z += 30.0;
        let (px, py) = crate::world_to_hex(cloud.points[0].x, cloud.points[0].y);
        let before = given.known(q + px, r + py);
        assert!(given.set(cloud.clone()) && !given.set(cloud));
        assert_ne!(given.known(q + px, r + py), before, "the point raised and the ground as it was");
    }

    /// The islands the world is known by, and what each comes to.
    const FINGERPRINTS: [(CellId, u64); 3] = [((0, 0), 0xc149ccd343e03b27), ((1, 1), 0xe8da6def169dca9e), ((-14, 4), 0x33caad1bd1ca8bcd)];
}
