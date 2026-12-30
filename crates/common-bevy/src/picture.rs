//! What a client is sent of a map, in place of every tile it holds. A
//! [`Page`] is one charted chunk drawn down: a few samples of how high
//! its open ground stands and how much of it is wooded or built on, how high the
//! floors hollowed out under it lie, the biome it is of, and which of its parts
//! joins which part of each chunk beside it, and where. Of what stands on it a
//! crag is left out, and of what is under it the ground a brow juts over
//! (`chart::Stand::drawn`): a way is found round both all the same. It is made of its chunk and
//! the seams it shares, at one resolution whatever the map, so a map
//! charting a chunk costs that chunk's page and nothing of the rest.
//!
//! An [`Atlas`] is the pages a reader holds of one map. It is enough
//! to find a way on: [`Atlas::route`] is the search a wagon's way is
//! found by (`chart::route`), over the same parts joined the same, so
//! the chunks a reader sees a way cross are the chunks the wagon
//! crosses, and it crosses from each to the next where the reader sees it. What the atlas lacks is the tiles, and so the steps inside a
//! chunk, which only the chart's holder fills in.
//!
//! Neither says anything of colour or of where on a screen it lies: a
//! reader lays the pages under a [`Frame`] of its own choosing.

use std::{collections::{BTreeMap, HashMap}, sync::LazyLock};

use bevy::prelude::*;
use common::{grid::HEADROOM, Biome};
use qrz::{Convert, Qrz};
use serde::{Deserialize, Serialize};

use crate::{
    chart::{place, route, toll, Chart, Gate, Leaf, Node, SIDES},
    chunk::{chunk_tiles, loc_to_chunk, ChunkId, CHUNK_RADIUS, CHUNK_TILES},
};

type Tile = (i32, i32);

/// How many samples a page holds of its chunk, and how many tiles lie
/// between one and the next: the tiles within two steps of the chunk's
/// centre on a lattice that far apart, which reaches the chunk's rim.
pub const SAMPLES: usize = 19;
const APART: i32 = 4;

/// The most a sample's share of full tiles is told apart into.
const SHARES: u8 = 15;

/// A sample is drawn hollow where one in so many of its tiles have a floor under
/// them: few enough that a tunnel is drawn whole however it runs between
/// the samples, and more than the foot of most overhangs has.
const HOLLOWED: usize = 2;

/// The main part of a chunk with no open tile, or none charted.
const NO_PART: u16 = u16::MAX;

/// Which sample each tile of a chunk is drawn by, in [`chunk_tiles`]
/// order: the one nearest it.
static NEAREST: LazyLock<Vec<u8>> = LazyLock::new(|| {
    let ring = |a: i32, b: i32| a.abs().max(b.abs()).max((a + b).abs());
    let centres: Vec<Tile> = (-2..=2).flat_map(|a| (-2..=2).map(move |b| (a, b))).filter(|&(a, b)| ring(a, b) <= 2).map(|(a, b)| (a * APART, b * APART)).collect();
    assert_eq!(centres.len(), SAMPLES);
    chunk_tiles(ChunkId(0, 0)).map(|tile| (0..SAMPLES).min_by_key(|&k| qrz::hex_distance(tile, centres[k])).unwrap_or(0) as u8).collect()
});

/// The tiles of a chunk's rim, each from its centre.
static RIM: LazyLock<Vec<Tile>> = LazyLock::new(|| Qrz::default().ring(CHUNK_RADIUS as u32).into_iter().map(|tile| (tile.q, tile.r)).collect());

/// The open ground of a chunk, drawn down.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Ground {
    /// The level its samples are told from.
    base: i32,
    /// How far over `base` the ground round each sample stands.
    rise: [i8; SAMPLES],
    /// What share of the tiles round each sample is full and drawn, of
    /// [`SHARES`], two samples to a byte.
    full: [u8; SAMPLES.div_ceil(2)],
}

/// Where a part of a chunk is left for a part of the one beside it
/// (`chart::Gate`), in a byte: the tile's turn on the chunk's rim, whether a way
/// of the world's runs through, and whether rock lies over it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Door(u8);

impl Door {
    const NONE: Door = Door(u8::MAX);
    const ROAD: u8 = 1 << 6;
    const UNDER: u8 = 1 << 7;

    fn of(gate: &Gate, chunk: ChunkId) -> Door {
        let centre = chunk.center();
        let turn = RIM.iter().position(|&off| off == (gate.by.q - centre.q, gate.by.r - centre.r)).expect("a chunk is left by its rim") as u8;
        Door(turn | if gate.road { Self::ROAD } else { 0 } | if gate.under { Self::UNDER } else { 0 })
    }

    /// The tile of `chunk` it leaves by.
    fn tile(self, chunk: ChunkId) -> Tile {
        let (centre, off) = (chunk.center(), RIM.get((self.0 & (Self::ROAD - 1)) as usize).copied().unwrap_or_default());
        (centre.q + off.0, centre.r + off.1)
    }

    fn road(self) -> bool {
        self.0 & Self::ROAD != 0
    }

    fn under(self) -> bool {
        self.0 & Self::UNDER != 0
    }
}

/// One charted chunk as a client is sent it, but for what few chunks have.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sketch {
    /// Its open ground, none where the map holds only what is under it.
    ground: Option<Ground>,
    /// Its main part (`Leaf::main`), which nearly every chunk is all of.
    main: u16,
    /// Where its main part joins the main part of the chunk on each side.
    doors: [Door; 6],
    /// How rough its ground is (`Leaf::rough`): what a way pays to
    /// cross it.
    rough: u8,
    /// The place of its biome in [`Biome::ALL`].
    biome: u8,
}

/// A part of a chunk joined to a part of the chunk on one of its sides,
/// where either is not its chunk's main part.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    part: u16,
    side: u8,
    into: u16,
    door: Door,
}

/// Floors under rock round one of a chunk's samples, and the level they lie
/// at. One sample has several where they lie one over another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hollow {
    sample: u8,
    level: i16,
}

/// One charted chunk drawn down.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub sketch: Sketch,
    pub links: Vec<Link>,
    /// Those of one sample from the highest down.
    pub hollows: Vec<Hollow>,
    /// The tiles bridges lie over, each by its place in the chunk: a deck is
    /// too narrow to be told by samples.
    pub decks: Vec<u16>,
}

impl Page {
    /// The page of `leaf`, whose island is of `biome`, as `chart` holds it: round
    /// each sample, the mean level of the open ground nearest it and the share of
    /// it that is full and drawn, and the mean level of each floor drawn under it
    /// that enough of it has; and how its parts join those of the chunks the chart
    /// holds beside it, the joins of other than main part to main part apart.
    pub fn of(chart: &Chart, leaf: &Leaf, biome: Biome) -> Page {
        let mut tiles = [0usize; SAMPLES];
        for &sample in NEAREST.iter() {
            tiles[sample as usize] += 1;
        }
        let (mut round, mut under) = ([(0i64, 0u32, 0u32); SAMPLES], vec![Vec::new(); SAMPLES]);
        for (at, stand) in leaf.stands() {
            let k = NEAREST[at] as usize;
            if stand.open() {
                round[k] = (round[k].0 + stand.z as i64, round[k].1 + stand.drawn as u32, round[k].2 + 1);
            } else if stand.under && stand.drawn {
                under[k].push(stand.z);
            }
        }
        let charted = round.iter().map(|sample| sample.2).sum::<u32>() > 0;
        let ground = charted.then(|| {
            let base = (round.iter().map(|sample| sample.0).sum::<i64>() / CHUNK_TILES as i64) as i32;
            let mut ground = Ground { base, rise: [0; SAMPLES], full: [0; SAMPLES.div_ceil(2)] };
            for (k, &(levels, full, count)) in round.iter().enumerate() {
                let count = count.max(1);
                ground.rise[k] = (levels.div_euclid(count as i64) - base as i64).clamp(i8::MIN as i64, i8::MAX as i64) as i8;
                let share = ((full * SHARES as u32 + count / 2) / count) as u8;
                ground.full[k / 2] |= share << (4 * (k % 2));
            }
            ground
        });
        let mut hollows = Vec::new();
        for (k, levels) in under.iter_mut().enumerate() {
            levels.sort_unstable_by(|a, b| b.cmp(a));
            // Floors nearer than a headroom are one, higher here and lower there
            for floor in levels.chunk_by(|over, under| over - under <= HEADROOM).filter(|floor| floor.len() * HOLLOWED >= tiles[k]) {
                let level = floor.iter().sum::<i32>().div_euclid(floor.len() as i32);
                hollows.push(Hollow { sample: k as u8, level: level.clamp(i16::MIN as i32, i16::MAX as i32) as i16 });
            }
        }
        let mut sketch = Sketch { ground, main: leaf.main().unwrap_or(NO_PART), doors: [Door::NONE; 6], rough: leaf.rough(), biome: biome as u8 };
        let mut links = Vec::new();
        for gate in chart.gates(leaf) {
            let beside = ChunkId(leaf.chunk().0 + SIDES[gate.side].0, leaf.chunk().1 + SIDES[gate.side].1);
            let door = Door::of(&gate, leaf.chunk());
            if Some(gate.part) == leaf.main() && chart.leaf(beside).and_then(|beside| beside.main()) == Some(gate.into) {
                sketch.doors[gate.side] = door;
            } else {
                links.push(Link { part: gate.part, side: gate.side as u8, into: gate.into, door });
            }
        }
        let decks = leaf.stands().filter(|(_, stand)| stand.deck).map(|(at, _)| at as u16).collect();
        Page { sketch, links, hollows, decks }
    }

    /// How high the open ground stands at `tile` of `chunk`, whose page this
    /// is, and what share of the ground round it is full and drawn, from 0 to 1;
    /// none where the tile is not of the chunk, or its open ground is not charted.
    pub fn at(&self, chunk: ChunkId, tile: Tile) -> Option<(i32, f32)> {
        let (k, ground) = (NEAREST[place(chunk.center(), tile)?] as usize, self.sketch.ground?);
        let share = ground.full[k / 2] >> (4 * (k % 2)) & 0xf;
        Some((ground.base + ground.rise[k] as i32, share as f32 / SHARES as f32))
    }

    /// The biome of the island the chunk is of.
    pub fn biome(&self) -> Biome {
        Biome::ALL.get(self.sketch.biome as usize).copied().unwrap_or(Biome::Meadow)
    }

    /// The level of the highest floor under rock at `tile` of `chunk`, whose
    /// page this is; none where nothing is hollow there.
    pub fn hollow(&self, chunk: ChunkId, tile: Tile) -> Option<i32> {
        if self.hollows.is_empty() {
            return None;
        }
        let k = NEAREST[place(chunk.center(), tile)?];
        self.hollows.iter().find(|hollow| hollow.sample == k).map(|hollow| hollow.level as i32)
    }
}

impl Page {
    /// Whether a bridge lies over `tile` of `chunk`, whose page this is.
    pub fn deck(&self, chunk: ChunkId, tile: Tile) -> bool {
        !self.decks.is_empty() && place(chunk.center(), tile).is_some_and(|at| self.decks.contains(&(at as u16)))
    }
}

/// A place a way goes through as it is drawn, and whether rock lies over it.
pub type Passed = (Tile, bool);

/// A part a reader finds joined to another: which, what a way pays to cross
/// to it, and where it crosses.
struct Joined {
    into: Node,
    toll: u32,
    by: Passed,
}

/// The pages a reader holds of one map: its ground, how its chunks
/// join, and the hubs that stood on it, each with the part of the ground
/// beside its hearth a way to it ends on.
#[derive(Clone, Debug, Default)]
pub struct Atlas {
    pages: HashMap<ChunkId, Page>,
    /// By its hearth's tile, the part a way to each hub ends on
    hubs: BTreeMap<Tile, Option<Node>>,
}

impl Atlas {
    /// Lays the page of `chunk` over what the atlas held of it, and lets go of the hubs it held there: those that
    /// stand in it still are marked anew ([`Atlas::mark`]). A page says
    /// how its chunk joins every chunk beside it, so what those said of
    /// joining it is let go too: they may be older.
    pub fn lay(&mut self, chunk: ChunkId, page: Page) {
        for (side, step) in SIDES.iter().enumerate() {
            let back = (side + 3) % 6;
            if let Some(held) = self.pages.get_mut(&ChunkId(chunk.0 + step.0, chunk.1 + step.1)) {
                held.sketch.doors[back] = Door::NONE;
                held.links.retain(|link| link.side as usize != back);
            }
        }
        self.pages.insert(chunk, page);
        self.hubs.retain(|&hub, _| chunk_of(hub) != chunk);
    }

    /// Marks `hubs` ([`hubs`]), each over what the atlas held of it.
    pub fn mark(&mut self, hubs: impl IntoIterator<Item = (Tile, Option<Node>)>) {
        self.hubs.extend(hubs);
    }

    pub fn page(&self, chunk: ChunkId) -> Option<&Page> {
        self.pages.get(&chunk)
    }

    /// Each hub the map holds, by its hearth's tile, in one order
    /// however the atlas was laid.
    pub fn hubs(&self) -> Vec<Tile> {
        self.hubs.keys().copied().collect()
    }

    /// The parts `node` is joined to, by side and part: what its own
    /// chunk's page says, and what each chunk beside it says of
    /// joining it.
    fn next(&self, (chunk, part): Node) -> Vec<Joined> {
        let Some(here) = self.pages.get(&chunk) else { return Vec::new() };
        let mut next = Vec::new();
        for (side, step) in SIDES.iter().enumerate() {
            let (beside, back) = (ChunkId(chunk.0 + step.0, chunk.1 + step.1), (side + 3) % 6);
            let Some(there) = self.pages.get(&beside) else { continue };
            let mains = [(chunk, here.sketch.doors[side]), (beside, there.sketch.doors[back])].into_iter().filter(|(_, door)| part == here.sketch.main && *door != Door::NONE);
            let mut doors: Vec<(u16, ChunkId, Door)> = mains.map(|(of, door)| (there.sketch.main, of, door)).collect();
            doors.extend(here.links.iter().filter(|link| link.part == part && link.side as usize == side).map(|link| (link.into, chunk, link.door)));
            doors.extend(there.links.iter().filter(|link| link.into == part && link.side as usize == back).map(|link| (link.part, beside, link.door)));
            doors.sort_by_key(|(into, ..)| *into);
            doors.dedup_by_key(|(into, ..)| *into);
            let rough = [here.sketch.rough, there.sketch.rough];
            next.extend(doors.into_iter().map(|(into, of, door)| Joined { into: (beside, into), toll: toll(door.road(), rough), by: (door.tile(of), door.under()) }));
        }
        next
    }

    /// The parts a way from `from` to `to` crosses on this map
    /// (`chart::route`): the chunks the way a wagon is sent by crosses.
    pub fn route(&self, from: Node, to: Node) -> Option<Vec<Node>> {
        route(from, to, |node| self.next(node).into_iter().map(|joined| (joined.into, joined.toll)).collect())
    }

    /// The way the map gives between every two hubs it joins, each from
    /// one hearth to the other by where it crosses from each chunk to the
    /// next.
    pub fn ways(&self) -> Vec<Vec<Passed>> {
        let hubs: Vec<(Tile, Node)> = self.hubs.iter().filter_map(|(&hub, &node)| Some((hub, node?))).collect();
        let pairs = (0..hubs.len()).flat_map(|a| (a + 1..hubs.len()).map(move |b| (a, b)));
        pairs
            .filter_map(|(a, b)| {
                let crossed = self.route(hubs[a].1, hubs[b].1)?;
                let by = crossed.windows(2).filter_map(|pair| self.next(pair[0]).into_iter().find(|joined| joined.into == pair[1])).map(|joined| joined.by);
                Some(std::iter::once((hubs[a].0, false)).chain(by).chain(std::iter::once((hubs[b].0, false))).collect())
            })
            .collect()
    }
}

/// What a client is sent of the hubs a way ends at by `leaf` of `chart`,
/// those whose hearths stand in it or on a tile beside it: each hearth's
/// tile, and the part of the open ground beside it, where there is any.
pub fn hubs(chart: &Chart, leaf: &Leaf) -> Vec<(Tile, Option<Node>)> {
    let chunk = leaf.chunk();
    let beside = SIDES.iter().filter_map(|step| chart.leaf(ChunkId(chunk.0 + step.0, chunk.1 + step.1)));
    let by = |hearth: &Tile| qrz::DIRECTIONS.iter().any(|d| chunk_of((hearth.0 + d.q, hearth.1 + d.r)) == chunk);
    let hearths = leaf.hearths().chain(beside.flat_map(|leaf| leaf.hearths()).filter(by));
    hearths.map(|hearth| (hearth, chart.ground(hearth).and_then(|hearth| chart.beside(hearth)).and_then(|beside| chart.node(beside)))).collect()
}

/// The chunk `tile` is of.
pub fn chunk_of(tile: Tile) -> ChunkId {
    loc_to_chunk(Qrz { q: tile.0, r: tile.1, z: 0 })
}

fn grid() -> qrz::Map {
    qrz::Map::new(common::grid::HEX_RADIUS, common::grid::RISE)
}

/// A square of ground as a reader looks at it: the tile at its middle
/// and how many tiles it is across, west to east. Everything is placed
/// by its tile's difference from the middle one, so ground far out in
/// the world is drawn as exactly as ground at its origin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub centre: Tile,
    pub across: f32,
}

impl Frame {
    /// How many world units the frame is across.
    fn span(&self) -> f32 {
        self.across * 1.5 * common::grid::HEX_RADIUS
    }

    /// Where in the frame a point `offset` from the centre of `tile` is:
    /// across and down, each from 0 to 1 inside it, north up.
    pub fn spot(&self, tile: Tile, offset: Vec3) -> Vec2 {
        let at: Vec3 = grid().convert(Qrz { q: tile.0 - self.centre.0, r: tile.1 - self.centre.1, z: 0 });
        Vec2::new(at.x + offset.x, at.z + offset.z) / self.span() + 0.5
    }

    /// The tile under a spot of the frame ([`Frame::spot`]).
    pub fn tile(&self, spot: Vec2) -> Tile {
        let at = (spot - 0.5) * self.span();
        let from: Qrz = grid().convert(Vec3::new(at.x, 0., at.y));
        (self.centre.0 + from.q, self.centre.1 + from.r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chunk::calculate_visible_chunks;
    use std::sync::Arc;

    /// The leaf of `chunk`, each tile at the level and fullness `lies`
    /// gives it.
    fn leaf(chunk: ChunkId, lies: impl Fn(Tile) -> (i32, bool)) -> Leaf {
        Leaf::of(chunk, chunk_tiles(chunk).map(lies).collect(), Vec::new()).unwrap()
    }

    /// The chunks within `reach` of the origin's charted as `lies` gives
    /// each tile, a hearth on each of `hearths`.
    fn charted(reach: u8, lies: impl Fn(Tile) -> (i32, bool), hearths: &[Tile]) -> Chart {
        let mut chart = Chart::default();
        for chunk in calculate_visible_chunks(ChunkId(0, 0), reach) {
            chart.lay(Arc::new(leaf(chunk, &lies).marked(hearths.iter().copied())));
        }
        chart
    }

    /// What a client holds of `chart` once it is sent every chunk, in
    /// the order `turn` puts them.
    fn sent(chart: &Chart, turn: impl Fn(&ChunkId) -> (i32, i32)) -> Atlas {
        let mut chunks: Vec<ChunkId> = chart.leaves().map(|leaf| leaf.chunk()).collect();
        chunks.sort_by_key(turn);
        let mut atlas = Atlas::default();
        for chunk in chunks {
            let leaf = chart.leaf(chunk).unwrap();
            atlas.lay(chunk, Page::of(chart, leaf, Biome::Meadow));
            atlas.mark(hubs(chart, leaf));
        }
        atlas
    }

    fn centre(n: i32, m: i32) -> Tile {
        (ChunkId(n, m).center().q, ChunkId(n, m).center().r)
    }

    /// The part the open ground of the column `tile` is of.
    fn node(chart: &Chart, tile: Tile) -> Option<Node> {
        chart.node(chart.ground(tile)?)
    }

    /// The chunks a way crosses, in turn.
    fn crossed(chart: &Chart, from: Tile, to: Tile) -> Option<Vec<ChunkId>> {
        let way = chart.way(chart.ground(from)?, chart.ground(to)?)?;
        let mut chunks: Vec<ChunkId> = way.iter().map(|leg| loc_to_chunk(leg.from)).chain(std::iter::once(chunk_of(to))).collect();
        chunks.dedup();
        Some(chunks)
    }

    /// Every tile of a chunk is drawn by a sample, each sample draws
    /// some, and a slope is told from flat ground.
    #[test]
    fn a_chunks_tiles_are_shared_among_its_samples() {
        assert_eq!(NEAREST.len(), CHUNK_TILES);
        let drawn: std::collections::HashSet<u8> = NEAREST.iter().copied().collect();
        assert_eq!(drawn.len(), SAMPLES);
        let alone = |lies: fn(Tile) -> (i32, bool)| {
            let mut chart = Chart::default();
            chart.lay(Arc::new(leaf(ChunkId(0, 0), lies)));
            Page::of(&chart, chart.leaf(ChunkId(0, 0)).unwrap(), Biome::Meadow)
        };
        let (flat, slope) = (alone(|_| (0, false)), alone(|(q, _)| (q, false)));
        assert_ne!(flat, slope);
        assert!(slope.at(ChunkId(0, 0), (8, -4)).unwrap().0 > slope.at(ChunkId(0, 0), (-8, 4)).unwrap().0);
    }

    /// A sketch stands where its ground does; says how much of the
    /// ground round a sample is full; and says nothing of a tile off its
    /// chunk. A chunk far out in the world is drawn down as the same
    /// ground at its origin.
    #[test]
    fn a_sketch_is_its_chunk_drawn_down() {
        let of = |chunk: ChunkId, lies: &dyn Fn(Tile) -> (i32, bool)| {
            let mut chart = Chart::default();
            chart.lay(Arc::new(leaf(chunk, lies)));
            Page::of(&chart, chart.leaf(chunk).unwrap(), Biome::Meadow)
        };
        let chunk = ChunkId(3, -2);
        let middle = centre(3, -2);
        let high = of(chunk, &|_| (900, false));
        assert_eq!(high.at(chunk, middle), Some((900, 0.)));
        assert_eq!(high.at(chunk, (middle.0 + 40, middle.1)), None);

        let wooded = of(chunk, &|(q, _)| (-3, q >= middle.0));
        let (east, west) = (wooded.at(chunk, (middle.0 + 8, middle.1 - 4)).unwrap(), wooded.at(chunk, (middle.0 - 8, middle.1 + 4)).unwrap());
        assert_eq!((east, west), ((-3, 1.), (-3, 0.)));
        let share = wooded.at(chunk, middle).unwrap().1;
        assert!(share > 0. && share < 1., "{share}");

        let lies = |from: Tile| move |(q, r): Tile| (700 + (q - from.0) * 2 - (r - from.1), (q - from.0 + r - from.1) % 3 == 0);
        let far = ChunkId(90_000, -40_000);
        assert_eq!(of(ChunkId(0, 0), &lies((0, 0))), of(far, &lies(centre(far.0, far.1))));
    }

    /// A reader holding only a map's sketches finds, between any two
    /// places, the chunks the map's own way crosses: over open ground,
    /// round a cliff by its one ramp, round rough ground, and none where
    /// the cliff is sheer. It finds them the same whatever order the
    /// sketches came in.
    #[test]
    fn a_reader_finds_the_chunks_a_wagon_crosses() {
        let high = |q: i32| if q > 0 { 6 } else { 0 };
        let ramp = |(q, r): Tile| (if (0..=6).contains(&q) && (20..=22).contains(&r) { q } else { high(q) }, false);
        let stepped = |(q, r): Tile| (if place(ChunkId(0, 0).center(), (q, r)).is_some() { q & 1 } else { 0 }, false);
        let (from, to) = (centre(-2, 0), centre(2, 0));
        assert!(!crossed(&charted(4, stepped, &[]), from, to).unwrap().contains(&ChunkId(0, 0)));
        for chart in [charted(4, |_| (0, false), &[]), charted(4, ramp, &[]), charted(4, stepped, &[])] {
            let wagons = crossed(&chart, from, to).expect("a way");
            for atlas in [sent(&chart, |chunk| (chunk.0, chunk.1)), sent(&chart, |chunk| (-chunk.1, chunk.0 * 7 % 5))] {
                let read = atlas.route(node(&chart, from).unwrap(), node(&chart, to).unwrap()).expect("the reader finds one too");
                assert_eq!(read.iter().map(|node| node.0).collect::<Vec<_>>(), wagons);
            }
        }
        let sheer = charted(4, |(q, _)| (high(q), false), &[]);
        assert_eq!(crossed(&sheer, from, to), None);
        assert_eq!(sent(&sheer, |chunk| (chunk.0, chunk.1)).route(node(&sheer, from).unwrap(), node(&sheer, to).unwrap()), None);
    }

    /// The chunks within `reach` of the origin's charted whole: the open ground at
    /// the level `hill` gives, the floors `under` it, and the ways `road` says.
    fn hollowed(reach: u8, hill: impl Fn(Tile) -> i32, under: impl Fn(Tile) -> Vec<i32>, road: impl Fn(Tile, i32) -> bool, hearths: &[Tile]) -> Chart {
        let mut chart = Chart::default();
        for chunk in calculate_visible_chunks(ChunkId(0, 0), reach) {
            let stand = |tile: Tile, z: i32, under: bool| crate::chart::Stand { z, full: false, road: road(tile, z), under, deck: false, drawn: under };
            let stands = chunk_tiles(chunk).enumerate().flat_map(|(at, tile)| std::iter::once(stand(tile, hill(tile), false)).chain(under(tile).into_iter().map(|z| stand(tile, z, true)).collect::<Vec<_>>()).map(move |stand| (at, stand))).collect();
            chart.lay(Arc::new(Leaf::laid(chunk, stands, Vec::new(), 1).unwrap().marked(hearths.iter().copied())));
        }
        chart
    }

    /// Whether `tile` is within `wide` of the straight line from `a` to `b`.
    fn by(tile: Tile, a: Tile, b: Tile, wide: i32) -> bool {
        qrz::hex_distance(tile, a) + qrz::hex_distance(tile, b) <= qrz::hex_distance(a, b) + wide
    }

    /// Through a hill a reader finds the way the wagon goes, by the tunnel
    /// under it, crosses each chunk where the wagon does, and is told where
    /// rock lies over it; and over open ground it keeps to the world's own ways
    /// as the wagon does.
    #[test]
    fn a_reader_follows_a_way_under_a_hill_and_by_a_road() {
        let (west, east) = (centre(-3, 0), centre(3, 0));
        // A ridge no way goes round
        let ridge = |tile: Tile| if tile.0.abs() <= 20 { 40 } else { 0 };
        let tunnel = |tile: Tile| if ridge(tile) > 0 && by(tile, west, east, 2) { vec![0] } else { Vec::new() };
        let bored = hollowed(4, ridge, tunnel, |tile, z| z == 0 && by(tile, west, east, 2), &[west, east]);
        // Rough ground with a way that goes round
        let bend = centre(0, 1);
        let rough = |tile: Tile| (tile.0 + 2 * tile.1).rem_euclid(3).min(1);
        let paved = hollowed(4, rough, |_| Vec::new(), |tile, _| by(tile, west, bend, 3) || by(tile, bend, east, 3), &[west, east]);
        for (chart, under) in [(bored, true), (paved, false)] {
            let wagons = crossed(&chart, west, east).expect("a way");
            let legs = chart.way(chart.ground(west).unwrap(), chart.ground(east).unwrap()).unwrap();
            for atlas in [sent(&chart, |chunk| (chunk.0, chunk.1)), sent(&chart, |chunk| (-chunk.1, chunk.0 * 7 % 5))] {
                let read = atlas.route(node(&chart, west).unwrap(), node(&chart, east).unwrap()).expect("the reader finds one too");
                assert_eq!(read.iter().map(|node| node.0).collect::<Vec<_>>(), wagons);
                let ways = atlas.ways();
                assert_eq!(ways.len(), 1);
                assert_eq!(ways[0].iter().any(|(_, under)| *under), under);
                assert!(ways[0].iter().all(|&(tile, rock)| rock == (under && ridge(tile) > 0)));
                let inside = &ways[0][1..ways[0].len() - 1];
                assert_eq!(inside.len(), legs.iter().filter(|leg| leg.by != leg.to).count());
                for (passed, leg) in inside.iter().zip(&legs) {
                    assert!(qrz::hex_distance(passed.0, (leg.by.q, leg.by.r)) <= 2, "{passed:?} is where {leg:?} leaves its chunk");
                }
            }
        }
    }

    /// Floors one over another are drawn each at its level, the highest of
    /// them where one is asked for; a floor too few tiles have is not drawn;
    /// and a map of what is under rock alone draws no ground over it.
    #[test]
    fn a_page_draws_what_is_hollow() {
        let chunk = ChunkId(0, 0);
        let chart = hollowed(0, |_| 90, |tile| match tile { (q, _) if q >= 5 => vec![50, 10], (q, _) if q <= -5 => vec![30 - q], (0, 0) => vec![20], _ => Vec::new() }, |_, _| false, &[]);
        let page = Page::of(&chart, chart.leaf(chunk).unwrap(), Biome::Meadow);
        let levels = |k: u8| page.hollows.iter().filter(|hollow| hollow.sample == k).map(|hollow| hollow.level).collect::<Vec<_>>();
        let sample = |tile: Tile| NEAREST[place(chunk.center(), tile).unwrap()];
        assert_eq!((page.hollow(chunk, (8, -4)), levels(sample((8, -4)))), (Some(50), vec![50, 10]));
        assert!(page.hollow(chunk, (-8, 4)).is_some_and(|level| (35..=39).contains(&level)), "a slope is one floor");
        assert_eq!((page.hollow(chunk, (0, 0)), page.at(chunk, (0, 0))), (None, Some((90, 0.))));

        // Nothing that is not drawn is on it, and the ways are found all the same
        let plain = Leaf::laid(chunk, chart.leaf(chunk).unwrap().stands().map(|(at, stand)| (at, crate::chart::Stand { full: at == 0, drawn: false, ..stand })).collect(), Vec::new(), 1).unwrap();
        let undrawn = Page::of(&chart, &plain, Biome::Cinder);
        assert_eq!((undrawn.hollows.len(), undrawn.at(chunk, chunk_tiles(chunk).next().unwrap()), undrawn.biome()), (0, Some((90, 0.)), Biome::Cinder));

        let mut alone = Chart::default();
        alone.lay(Arc::new(chart.leaf(chunk).unwrap().shown(None, |_, stand| stand.under).unwrap()));
        let page = Page::of(&alone, alone.leaf(chunk).unwrap(), Biome::Meadow);
        assert_eq!((page.hollow(chunk, (8, -4)), page.at(chunk, (8, -4))), (Some(50), None));
    }

    /// A chunk cut in two by a wall joins its sides only part to part: a
    /// reader does not cross the wall where the map's own way does not.
    #[test]
    fn a_cut_chunk_is_crossed_only_where_it_joins() {
        // A wall down the middle chunk, and no chunk north or south to go round by
        let wall = |(q, _): Tile| (0, q == 0);
        let mut chart = Chart::default();
        for chunk in [ChunkId(-1, 0), ChunkId(0, 0), ChunkId(1, 0)] {
            chart.lay(Arc::new(leaf(chunk, wall)));
        }
        let (from, to) = (centre(-1, 0), centre(1, 0));
        assert_eq!(crossed(&chart, from, to), None);
        let atlas = sent(&chart, |chunk| (chunk.0, chunk.1));
        assert_eq!(atlas.route(node(&chart, from).unwrap(), node(&chart, to).unwrap()), None);
        assert!(atlas.route(node(&chart, from).unwrap(), node(&chart, (-3, 0)).unwrap()).is_some(), "it reaches its own side of the wall");
    }

    /// A map charted over is read as it now lies: a chunk walled since
    /// is crossed no more once its sketch has come, though the chunks
    /// beside it were sent before.
    #[test]
    fn a_sketch_laid_over_takes_its_seams_with_it() {
        let open = charted(1, |_| (0, false), &[]);
        let mut atlas = sent(&open, |chunk| (chunk.0, chunk.1));
        let (from, to) = (node(&open, centre(-1, 0)).unwrap(), node(&open, centre(1, 0)).unwrap());
        assert!(atlas.route(from, to).is_some_and(|crossed| crossed.iter().any(|node| node.0 == ChunkId(0, 0))));

        let mut walled = open.clone();
        walled.lay(Arc::new(leaf(ChunkId(0, 0), |_| (0, true))));
        atlas.lay(ChunkId(0, 0), Page::of(&walled, walled.leaf(ChunkId(0, 0)).unwrap(), Biome::Meadow));
        let read = atlas.route(from, to).expect("round it");
        assert!(read.iter().all(|node| node.0 != ChunkId(0, 0)));
        assert_eq!(Some(read.iter().map(|node| node.0).collect::<Vec<_>>()), crossed(&walled, centre(-1, 0), centre(1, 0)));
    }

    /// A hearth on its chunk's edge is come to by the first open tile
    /// beside it, in the next chunk once that is charted: charted after
    /// the hearth's own, or charted over, it is where the way ends for a
    /// reader as for the map.
    #[test]
    fn a_way_ends_where_the_ground_beside_the_hearth_now_lies() {
        let step = qrz::DIRECTIONS[0];
        let hearth = chunk_tiles(ChunkId(0, 0)).find(|&(q, r)| chunk_of((q + step.q, r + step.r)) != ChunkId(0, 0)).unwrap();
        let next = chunk_of((hearth.0 + step.q, hearth.1 + step.r));
        let mut chart = Chart::default();
        let mut atlas = Atlas::default();
        let end = |chart: &Chart| chart.node(chart.beside(chart.ground(hearth).unwrap()).unwrap()).unwrap();
        let mut ends = Vec::new();
        for (chunk, full) in [(ChunkId(0, 0), false), (next, false), (next, true)] {
            chart.lay(Arc::new(leaf(chunk, |tile| (0, full || tile == hearth)).marked(std::iter::once(hearth))));
            atlas.lay(chunk, Page::of(&chart, chart.leaf(chunk).unwrap(), Biome::Meadow));
            atlas.mark(hubs(&chart, chart.leaf(chunk).unwrap()));
            assert_eq!(atlas.hubs.get(&hearth), Some(&Some(end(&chart))));
            ends.push(end(&chart).0);
        }
        assert_eq!(ends, [ChunkId(0, 0), next, ChunkId(0, 0)]);
    }

    /// A map's hubs are joined two by two, each way from one hearth to
    /// the other; a map of one hub has no way.
    #[test]
    fn a_way_joins_every_two_hubs() {
        let (west, east) = (centre(-2, 0), centre(2, 1));
        let joined = sent(&charted(3, |_| (0, false), &[west, east]), |chunk| (chunk.0, chunk.1));
        assert_eq!(joined.hubs(), vec![west, east]);
        let ways = joined.ways();
        assert_eq!(ways.len(), 1);
        assert_eq!((ways[0][0], ways[0][ways[0].len() - 1]), ((west, false), (east, false)));
        assert!(ways[0].len() > 2);
        let on = |(tile, _): &Passed| [west, east].iter().map(|&hub| qrz::hex_distance(*tile, hub)).sum::<i32>() < qrz::hex_distance(west, east) * 3 / 2;
        assert!(ways[0].iter().all(on), "it goes by where each chunk is left, between the two");
        assert!(sent(&charted(3, |_| (0, false), &[west]), |chunk| (chunk.0, chunk.1)).ways().is_empty());
    }

    /// North is up and east is right, a spot of a frame is the tile
    /// drawn there, and a frame far out lays its ground as one at the
    /// origin does.
    #[test]
    fn a_frame_is_laid_north_up() {
        let frame = Frame { centre: (0, 0), across: 64. };
        let (middle, north, east) = (frame.spot((0, 0), Vec3::ZERO), frame.spot((0, -3), Vec3::ZERO), frame.spot((4, -2), Vec3::ZERO));
        assert_eq!(middle, Vec2::splat(0.5));
        assert!(north.y < middle.y && north.x == middle.x);
        assert!(east.x > middle.x && east.y == middle.y);
        assert!(frame.spot((0, 0), Vec3::X).x > middle.x);
        let far = Frame { centre: (2_000_000, -900_000), across: 64. };
        for tile in [(0, 0), (0, -3), (4, -2), (-7, 5)] {
            assert_eq!(frame.tile(frame.spot(tile, Vec3::ZERO)), tile);
            assert_eq!(far.spot((far.centre.0 + tile.0, far.centre.1 + tile.1), Vec3::ZERO), frame.spot(tile, Vec3::ZERO));
        }
    }
}
