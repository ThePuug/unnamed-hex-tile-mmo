//! The ground as a map holds it, and the way a cart takes over it. A
//! [`Leaf`] is one chunk as it stood when it was charted: every tile of its
//! open ground, and those of the floors under rock its holder has walked by,
//! each a [`Stand`]; and where a hub's hearth stood. A [`Chart`] is the
//! leaves a map holds,
//! and [`Chart::way`] the way over them from one tile to another, by the
//! steps a walker takes ([`crate::path`]): to a neighbour no more than a
//! level up or down and not full. A chart laid for a body that climbs more
//! ([`Leaf::climbed`]), a herd's, joins its tiles by that body's steps.
//!
//! A way is searched a chunk at a time and never a tile at a time. Within
//! a leaf the tiles that reach each other are one part, whether they lie side
//! by side or one over another; a way crosses
//! from a part of one leaf to a part of the next by one [`Gate`], the legal
//! step between them nearest the middle of the side they share, and one the
//! world's own ways run over before any that they do not. The
//! search is over parts alone ([`route`]): the chunks cheapest to cross,
//! each dearer the rougher its ground ([`Leaf::rough`]) but where a way of
//! the world's runs from one to the next ([`toll`]), knowing only
//! that and which part joins which. Whoever holds that much of a
//! chart, with none of its tiles, finds the same chunks
//! (`crate::picture::Atlas`). The steps inside each chunk are filled in
//! after, so a way is a [`Leg`] to a chunk. A chart is what was charted and stays so: a
//! way found on one is tried against another, the ground as it lies now,
//! a leg at a time ([`Chart::open`]).

use std::{
    cmp::Reverse,
    collections::{BinaryHeap, HashMap, HashSet, VecDeque},
    ops::Range,
    sync::Arc,
};

use qrz::Qrz;

use crate::{
    chunk::{chunk_tiles, loc_to_chunk, ChunkId, CHUNK_RADIUS, CHUNK_TILES},
    resources::map::Map,
    systems::movement::{is_full, Climb, COVER_FULL},
};

type Tile = (i32, i32);

/// A tile's place in its chunk, in the order [`chunk_tiles`] yields them;
/// none where `tile` is not of the chunk centred on `centre`.
pub(crate) fn place(centre: Qrz, tile: Tile) -> Option<usize> {
    let (dq, dr) = (tile.0 - centre.q, tile.1 - centre.r);
    let r = CHUNK_RADIUS;
    if dq.abs() > r || dr.abs() > r || (dq + dr).abs() > r {
        return None;
    }
    let before: i32 = (-r..dq).map(|row| 2 * r + 1 - row.abs()).sum();
    Some((before + dr - (-r).max(-dq - r)) as usize)
}

/// How many bytes of a kept leaf are its open ground ([`Leaf::kept`]), and
/// how many a bit to each of its columns takes.
const GROUND_KEPT: usize = 4 + 2 * CHUNK_TILES + BITS_KEPT;
const BITS_KEPT: usize = CHUNK_TILES.div_ceil(8);

/// A bit to each column of a chunk, set where `set` says.
fn bits(set: impl Fn(usize) -> bool) -> [u8; BITS_KEPT] {
    let mut bits = [0; BITS_KEPT];
    for at in (0..CHUNK_TILES).filter(|&at| set(at)) {
        bits[at / 8] |= 1 << (at % 8);
    }
    bits
}

/// A tile as charted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stand {
    pub z: i32,
    pub full: bool,
    /// Whether one of the world's own ways runs over it.
    pub road: bool,
    /// Whether rock lies over it, and not the sky.
    pub under: bool,
    /// Whether it is a bridge's deck, which lies over the open ground of its
    /// column and is none.
    pub deck: bool,
    /// Whether a picture of it is marked there (`crate::picture`): under the sky
    /// where it is full by more than boulders, and under rock where it is
    /// hollowed out of it ([`Made::bored`]). No way asks it.
    pub drawn: bool,
}

impl Stand {
    /// Whether it is its column's open ground.
    pub fn open(&self) -> bool {
        !self.under && !self.deck
    }
}

/// What the world made of a tile that a [`Map`] does not say.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Made {
    /// Whether one of the world's own ways runs over it.
    pub road: bool,
    /// Whether it is hollowed out of the rock, and not ground a brow juts over.
    pub bored: bool,
}

/// One chunk as charted: its tiles, which of them reach each other inside
/// it, and where a hearth stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Leaf {
    chunk: ChunkId,
    /// Its tiles, column by column in [`chunk_tiles`] order, each column's
    /// from the highest down.
    stands: Vec<Stand>,
    /// Where each column's tiles begin among them, and after the last where
    /// they end.
    columns: Vec<u16>,
    /// Each tile's part: tiles of one part reach each other by a walker's
    /// steps without leaving the chunk. A full tile is of none.
    parts: Vec<Option<u16>>,
    /// The part most of its open ground is of, the lowest where two tie;
    /// none where all of that is full, or none of it is charted.
    main: Option<u16>,
    /// The share of its open ground that is not smooth ([`Leaf::rough`]).
    rough: u8,
    /// The place of each tile a hub's hearth stands on, rising.
    hearths: Vec<u16>,
    /// The most levels apart two tiles side by side are a step
    levels: u32,
}

impl Leaf {
    /// The chunk as `tiles` say its open ground lies, each a level and whether
    /// it is full, in [`chunk_tiles`] order, a hearth standing at each of the
    /// places `hearths` names. None where they are not a chunk's.
    pub fn of(chunk: ChunkId, tiles: Vec<(i32, bool)>, hearths: Vec<u16>) -> Option<Leaf> {
        Leaf::climbed(chunk, tiles, hearths, Climb::WALK)
    }

    /// [`Leaf::of`], its tiles joined by what `climb` steps: a blockade is
    /// full to it as anything built is.
    pub fn climbed(chunk: ChunkId, tiles: Vec<(i32, bool)>, hearths: Vec<u16>, climb: Climb) -> Option<Leaf> {
        let stands = tiles.into_iter().enumerate().map(|(at, (z, full))| (at, Stand { z, full, road: false, under: false, deck: false, drawn: full })).collect();
        Leaf::laid(chunk, stands, hearths, climb.levels as u32)
    }

    /// The chunk with `stands` for its tiles, each by its column's place, in any
    /// order. None where a place is not a chunk's, or where they are the open
    /// ground of some of its columns and not of all.
    pub fn laid(chunk: ChunkId, mut stands: Vec<(usize, Stand)>, mut hearths: Vec<u16>, levels: u32) -> Option<Leaf> {
        stands.sort_unstable_by_key(|(at, stand)| (*at, Reverse(stand.z)));
        stands.dedup_by_key(|(at, stand)| (*at, stand.z));
        let open: Vec<usize> = stands.iter().filter(|(_, stand)| stand.open()).map(|(at, _)| *at).collect();
        if !(open.is_empty() || open.iter().copied().eq(0..CHUNK_TILES)) || stands.last().is_some_and(|(at, _)| *at >= CHUNK_TILES) || hearths.iter().any(|&at| at as usize >= CHUNK_TILES) {
            return None;
        }
        hearths.sort();
        hearths.dedup();
        let mut columns = vec![0u16; CHUNK_TILES + 1];
        for (at, _) in &stands {
            columns[at + 1] += 1;
        }
        for at in 0..CHUNK_TILES {
            columns[at + 1] += columns[at];
        }
        let parts = vec![None; stands.len()];
        let mut leaf = Leaf { chunk, stands: stands.into_iter().map(|(_, stand)| stand).collect(), columns, parts, main: None, rough: 0, hearths, levels };

        let mut next = 0;
        for (at, tile) in chunk_tiles(chunk).enumerate() {
            for k in leaf.column(at) {
                if leaf.stands[k].full || leaf.parts[k].is_some() {
                    continue;
                }
                leaf.parts[k] = Some(next);
                let mut open = vec![(k, tile)];
                while let Some((k, tile)) = open.pop() {
                    for (to, beside) in leaf.stepped(k, tile).collect::<Vec<_>>() {
                        if leaf.parts[to].is_none() {
                            leaf.parts[to] = Some(next);
                            open.push((to, beside));
                        }
                    }
                }
                next += 1;
            }
        }
        let mut sizes = vec![0u32; next as usize];
        for part in leaf.open().filter_map(|k| leaf.parts[k]) {
            sizes[part as usize] += 1;
        }
        leaf.main = (0..next).filter(|&part| sizes[part as usize] > 0).max_by_key(|&part| (sizes[part as usize], Reverse(part)));

        let ground: Vec<Stand> = leaf.open().map(|k| leaf.stands[k]).collect();
        let (mut pairs, mut uneven) = (0u32, 0u32);
        for (here, tile) in ground.iter().zip(chunk_tiles(chunk)) {
            for d in qrz::DIRECTIONS.iter() {
                let Some(to) = place(chunk.center(), (tile.0 + d.q, tile.1 + d.r)) else { continue };
                pairs += 1;
                uneven += (here.full || ground[to].full || here.z != ground[to].z) as u32;
            }
        }
        leaf.rough = ((uneven * u8::MAX as u32 + pairs / 2) / pairs.max(1)) as u8;
        Some(leaf)
    }

    /// Where the tiles of the column at place `at` lie among the leaf's.
    fn column(&self, at: usize) -> Range<usize> {
        self.columns[at] as usize..self.columns[at + 1] as usize
    }

    /// Where the tiles of its open ground lie among the leaf's, column by
    /// column: none of them where only what is under rock is charted.
    fn open(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.stands.len()).filter(|&k| self.stands[k].open())
    }

    /// The column of its highest tile, the first of them where several are.
    pub fn highest(&self) -> Option<Tile> {
        let (at, _) = self.stands().max_by_key(|&(at, stand)| (stand.z, Reverse(at)))?;
        chunk_tiles(self.chunk).nth(at)
    }

    /// Its tiles, each with its column's place, in [`chunk_tiles`] order and
    /// from the highest of a column down.
    pub fn stands(&self) -> impl Iterator<Item = (usize, Stand)> + '_ {
        (0..CHUNK_TILES).flat_map(move |at| self.column(at).map(move |k| (at, self.stands[k])))
    }

    /// The tiles of the chunk a step from the one at `k`, which stands on
    /// `tile`, none of them full, each with where it stands.
    fn stepped(&self, k: usize, tile: Tile) -> impl Iterator<Item = (usize, Tile)> + '_ {
        let (centre, z) = (self.chunk.center(), self.stands[k].z);
        qrz::DIRECTIONS.iter().filter_map(move |d| {
            let beside = (tile.0 + d.q, tile.1 + d.r);
            let to = self.column(place(centre, beside)?).find(|&to| !self.stands[to].full && self.steps_between(self.stands[to].z, z))?;
            Some((to, beside))
        })
    }

    /// How rough the chunk's open ground is, from none of it to all: the
    /// share of its pairs of tiles side by side that are not two open
    /// tiles on one level. What a way pays to cross it ([`toll`]).
    pub fn rough(&self) -> u8 {
        self.rough
    }

    /// The part most of the chunk's open ground is of; none where all of it
    /// is full, or none of it is charted.
    pub fn main(&self) -> Option<u16> {
        self.main
    }

    /// The chunk as `map` holds it now, `made` saying of each tile what the world
    /// made of it; or none while the map lacks any column of it. A bridge's deck
    /// is a way as the world's own are, and the ground it stands on is full.
    pub fn read(map: &Map, chunk: ChunkId, made: impl Fn(Qrz) -> Made) -> Option<Leaf> {
        let mut stands = Vec::with_capacity(CHUNK_TILES);
        for (at, (q, r)) in chunk_tiles(chunk).enumerate() {
            let (open, _) = map.get_by_qr(q, r)?;
            let met = map.column(q, r);
            stands.extend(std::iter::once(open).chain(map.ground_under(q, r)).map(|tile| {
                let (Made { road, bored }, cover, under) = (made(tile), map.cover_on(tile), tile != open);
                let drawn = if under { bored } else { cover.fullness() as usize >= COVER_FULL as usize + cover.boulders().count() };
                (at, Stand { z: tile.z, full: is_full(map, tile) || !met.contains(&tile), road, under, deck: false, drawn })
            }));
            stands.extend(map.decks(q, r).into_iter().map(|tile| (at, Stand { z: tile.z, full: is_full(map, tile), road: true, under: false, deck: true, drawn: false })));
        }
        let hearth = |&(_, (q, r)): &(usize, Tile)| common::building::standing(map.cover_at(q, r)).is_some_and(|construct| construct.kind == common::building::Kind::Hearth);
        let hearths = chunk_tiles(chunk).enumerate().filter(hearth).map(|(at, _)| at as u16).collect();
        Leaf::laid(chunk, stands, hearths, Climb::WALK.levels as u32)
    }

    /// What a map that `held` this much of the chunk holds of it once its
    /// holder is shown those of these tiles `shown` names: them as they lie
    /// here, and the rest as it held them. The open ground is shown whole or
    /// not at all, and its hearths and its bridges with it. None where it holds nothing.
    pub fn shown(&self, held: Option<&Leaf>, shown: impl Fn(Qrz, Stand) -> bool) -> Option<Leaf> {
        let tiles: Vec<Tile> = chunk_tiles(self.chunk).collect();
        let mut stands: Vec<(usize, Stand)> = self.stands().filter(|&(at, stand)| shown(Qrz { q: tiles[at].0, r: tiles[at].1, z: stand.z }, stand)).collect();
        let open = stands.iter().any(|(_, stand)| stand.open());
        let named: HashSet<(usize, i32)> = stands.iter().map(|(at, stand)| (*at, stand.z)).collect();
        stands.extend(held.into_iter().flat_map(Leaf::stands).filter(|(at, stand)| (stand.under || !open) && !named.contains(&(*at, stand.z))));
        let hearths = if open { self.hearths.clone() } else { held.map_or(Vec::new(), |held| held.hearths.clone()) };
        if stands.is_empty() { None } else { Leaf::laid(self.chunk, stands, hearths, self.levels) }
    }

    /// Each tile of the chunk a hub's hearth stood on as it was charted.
    pub fn hearths(&self) -> impl Iterator<Item = Tile> + '_ {
        chunk_tiles(self.chunk).enumerate().filter(|(at, _)| self.hearths.binary_search(&(*at as u16)).is_ok()).map(|(_, tile)| tile)
    }

    pub fn chunk(&self) -> ChunkId {
        self.chunk
    }

    /// The leaf as a store keeps it: a level the rest are told from, the
    /// level of each tile of its open ground from that, a bit to each that is
    /// full, then how many hearths and the place of each; then whether its open
    /// ground is charted at all, a bit to each tile of it a way runs over, and
    /// how many tiles it has besides, each by its place, its level, and whether it
    /// is full, has a way, is drawn and is a bridge's deck, not under rock; then a bit to each tile of its open
    /// ground that is drawn.
    pub fn kept(&self) -> Vec<u8> {
        let base = self.stands.first().map_or(0, |stand| stand.z);
        let level = |stand: &Stand| ((stand.z - base).clamp(i16::MIN as i32, i16::MAX as i32) as i16).to_le_bytes();
        let ground: Vec<Stand> = self.open().map(|k| self.stands[k]).collect();
        let mut kept = base.to_le_bytes().to_vec();
        kept.extend((0..CHUNK_TILES).flat_map(|at| ground.get(at).map_or([0; 2], level)));
        kept.extend(bits(|at| ground.get(at).is_some_and(|stand| stand.full)));
        kept.extend((self.hearths.len() as u16).to_le_bytes());
        kept.extend(self.hearths.iter().flat_map(|at| at.to_le_bytes()));
        kept.push(!ground.is_empty() as u8);
        kept.extend(bits(|at| ground.get(at).is_some_and(|stand| stand.road)));
        kept.extend(((self.stands.len() - ground.len()) as u16).to_le_bytes());
        for (at, stand) in self.stands().filter(|(_, stand)| !stand.open()) {
            kept.extend((at as u16).to_le_bytes());
            kept.extend(level(&stand));
            kept.push(stand.full as u8 | (stand.road as u8) << 1 | (stand.drawn as u8) << 2 | (stand.deck as u8) << 3);
        }
        kept.extend(bits(|at| ground.get(at).is_some_and(|stand| stand.drawn)));
        kept
    }

    /// Whether `kept` keeps a leaf's ground and says nothing of its
    /// hearths, not even that it has none: it is recalled with none, and
    /// is [`Leaf::marked`] by whoever knows where they stand.
    pub fn unmarked(kept: &[u8]) -> bool {
        kept.len() == GROUND_KEPT
    }

    /// The leaf with a hearth on each of `hearths` that is a tile of its
    /// chunk, beside those it holds.
    pub fn marked(&self, hearths: impl Iterator<Item = Tile>) -> Leaf {
        let centre = self.chunk.center();
        let mut leaf = self.clone();
        leaf.hearths.extend(hearths.filter_map(|tile| place(centre, tile)).map(|at| at as u16));
        leaf.hearths.sort();
        leaf.hearths.dedup();
        leaf
    }

    /// The leaf of `chunk` that `kept` keeps ([`Leaf::kept`]); none where
    /// it is no leaf. One that ends after its open ground or its hearths has
    /// nothing under rock and no way, and one that says nothing of what is
    /// drawn has all of it that is full or under rock drawn.
    pub fn recalled(chunk: ChunkId, kept: &[u8]) -> Option<Leaf> {
        let mut left = kept;
        let mut take = |count: usize| {
            let (taken, rest) = left.split_at_checked(count)?;
            left = rest;
            Some(taken)
        };
        let two = |bytes: &[u8]| [bytes[0], bytes[1]];
        let set = |bits: &[u8], at: usize| bits[at / 8] >> (at % 8) & 1 == 1;
        let base = i32::from_le_bytes(take(4)?.try_into().ok()?);
        let (levels, full) = (take(2 * CHUNK_TILES)?, take(BITS_KEPT)?);
        let hearths = match take(2) {
            Some(count) => take(2 * u16::from_le_bytes(two(count)) as usize)?.chunks(2).map(|at| u16::from_le_bytes(two(at))).collect(),
            None => Vec::new(),
        };
        let mut stands = Vec::with_capacity(CHUNK_TILES);
        let open = take(1).map(|open| open[0] == 1);
        let roads = if open.is_some() { take(BITS_KEPT)? } else { &[0; BITS_KEPT] };
        if open.unwrap_or(true) {
            stands.extend((0..CHUNK_TILES).map(|at| (at, Stand { z: base + i16::from_le_bytes(two(&levels[2 * at..])) as i32, full: set(full, at), road: set(roads, at), under: false, deck: false, drawn: set(full, at) })));
        }
        if open.is_some() {
            let count = u16::from_le_bytes(two(take(2)?)) as usize;
            stands.extend(take(5 * count)?.chunks(5).map(|floor| (u16::from_le_bytes(two(floor)) as usize, Stand { z: base + i16::from_le_bytes(two(&floor[2..])) as i32, full: floor[4] & 1 == 1, road: floor[4] >> 1 & 1 == 1, under: floor[4] >> 3 & 1 == 0, deck: floor[4] >> 3 & 1 == 1, drawn: floor[4] >> 2 & 1 == 1 })));
        }
        let drawn = take(BITS_KEPT);
        for (at, stand) in &mut stands {
            stand.drawn = drawn.map_or(stand.full || stand.under, |drawn| if stand.open() { set(drawn, *at) } else { stand.drawn });
        }
        if left.is_empty() { Leaf::laid(chunk, stands, hearths, Climb::WALK.levels as u32) } else { None }
    }

    /// Whether tiles side by side at the levels `a` and `b` are a step
    /// apart to what the leaf is laid for.
    fn steps_between(&self, a: i32, b: i32) -> bool {
        a.abs_diff(b) <= self.levels
    }

    /// Where `tile` lies among the leaf's, where it is charted and not full.
    fn stood(&self, tile: Qrz) -> Option<usize> {
        let at = place(self.chunk.center(), (tile.q, tile.r))?;
        self.column(at).find(|&k| self.stands[k].z == tile.z && !self.stands[k].full)
    }

    /// How many steps each tile of the chunk is from `from` without
    /// leaving it, by where it lies among the leaf's; none where it has no way.
    fn steps(&self, from: Qrz) -> Vec<Option<u32>> {
        let mut steps = vec![None; self.stands.len()];
        let Some(k) = self.stood(from) else { return steps };
        steps[k] = Some(0);
        let mut open = VecDeque::from([(k, (from.q, from.r), 0)]);
        while let Some((k, tile, taken)) = open.pop_front() {
            for (to, beside) in self.stepped(k, tile) {
                if steps[to].is_none() {
                    steps[to] = Some(taken + 1);
                    open.push_back((to, beside, taken + 1));
                }
            }
        }
        steps
    }

    /// The tiles of a shortest walk inside the chunk from `from` to
    /// `to`, both ends in it; none where the chunk gives no way.
    fn walk(&self, from: Qrz, to: Qrz) -> Option<Vec<Qrz>> {
        let steps = self.steps(to);
        let (mut k, mut walk) = (self.stood(from)?, vec![from]);
        let mut left = steps[k]?;
        while left > 0 {
            let here = walk[walk.len() - 1];
            let (next, (q, r)) = self.stepped(k, (here.q, here.r)).find(|&(to, _)| steps[to] == Some(left - 1))?;
            walk.push(Qrz { q, r, z: self.stands[next].z });
            (k, left) = (next, left - 1);
        }
        Some(walk)
    }
}

/// The chunks beside a chunk, as steps of its number, each across from
/// the one three on: the sides a part is joined through.
pub const SIDES: [(i32, i32); 6] = [(1, 0), (0, 1), (-1, 1), (-1, 0), (0, -1), (1, -1)];

/// Which side of `chunk` the chunk `beside` is on; none where it is not
/// beside it.
pub fn side(chunk: ChunkId, beside: ChunkId) -> Option<usize> {
    SIDES.iter().position(|&(n, m)| (chunk.0 + n, chunk.1 + m) == (beside.0, beside.1))
}

/// A part of a chunk: what a way is searched over.
pub type Node = (ChunkId, u16);

/// Where a way crosses from a part of a chunk to a part of the one beside it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gate {
    pub part: u16,
    /// Which side of the chunk it is through ([`SIDES`]).
    pub side: usize,
    /// The part of the chunk on that side it comes into.
    pub into: u16,
    /// The tile left and the tile stepped onto.
    pub by: Qrz,
    pub onto: Qrz,
    /// Whether one of the world's own ways runs through it.
    pub road: bool,
    /// Whether rock lies over it.
    pub under: bool,
}

/// What a way pays to come onto a chunk over smooth ground. Over the
/// roughest ([`Leaf::rough`]) it pays that and `u8::MAX` more, so this is how
/// far round a way goes to keep off rough ground: the lower, the further.
pub const SMOOTH: u32 = 128;

/// What a way pays to cross from one chunk to the next, whose ground is as
/// rough as `rough` says of the two: by one of the world's own ways, a `road`,
/// what smooth ground costs whatever the ground about it is.
pub fn toll(road: bool, rough: [u8; 2]) -> u32 {
    if road { SMOOTH } else { SMOOTH + (rough[0] as u32 + rough[1] as u32) / 2 }
}

/// The parts a way from `from` to `to` crosses, both ends among them,
/// where `next` gives the parts each is joined to and what it pays to cross
/// to each ([`toll`]): the cheapest there can be, and of those the
/// ones met first, nearest `to` first. None where nothing joins them.
/// The same parts and the same `next` in the same order give the same way,
/// whoever asks.
pub fn route(from: Node, to: Node, mut next: impl FnMut(Node) -> Vec<(Node, u32)>) -> Option<Vec<Node>> {
    let goal = to.0.center();
    let key = |node: Node| {
        let centre = node.0.center();
        (qrz::hex_distance((centre.q, centre.r), (goal.q, goal.r)), node.0 .0, node.0 .1, node.1)
    };
    let mut came: HashMap<Node, (u32, Option<Node>)> = HashMap::from([(from, (0, None))]);
    let mut open = BinaryHeap::from([Reverse((0u32, key(from)))]);
    while let Some(Reverse((paid, (_, n, m, part)))) = open.pop() {
        let at = (ChunkId(n, m), part);
        if came.get(&at).is_some_and(|&(best, _)| best < paid) {
            continue;
        }
        if at == to {
            let mut way = vec![at];
            while let Some(back) = came[&way[way.len() - 1]].1 {
                way.push(back);
            }
            way.reverse();
            return Some(way);
        }
        for (onto, toll) in next(at) {
            let owed = paid + toll;
            if came.get(&onto).is_some_and(|&(best, _)| best <= owed) {
                continue;
            }
            came.insert(onto, (owed, Some(at)));
            open.push(Reverse((owed, key(onto))));
        }
    }
    None
}

/// One stretch of a way, over one chunk: from `from` to `by` inside it
/// and then the one step onto `to`, the first tile of the next. The last
/// leg ends inside its chunk, `by` and `to` the same tile. `steps` is how
/// many it takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Leg {
    pub from: Qrz,
    pub by: Qrz,
    pub to: Qrz,
    pub steps: u32,
}

/// `way` gone the other way, from its end to its start: a leg to each
/// chunk still, each walked inside its chunk and then stepped out of.
pub fn reversed(way: &[Leg]) -> Vec<Leg> {
    // One whose last leg ends a step past its chunk begins with that step
    let end = way.last().filter(|leg| leg.by != leg.to).map(|leg| Leg { from: leg.to, by: leg.to, to: leg.by, steps: 1 });
    let legs = (0..way.len()).rev().map(|k| {
        let (leg, to) = (way[k], if k > 0 { way[k - 1].by } else { way[k].from });
        // A leg may end where it stands, with no step out to turn
        Leg { from: leg.by, by: leg.from, to, steps: leg.steps - (leg.by != leg.to) as u32 + (to != leg.from) as u32 }
    });
    end.into_iter().chain(legs).collect()
}

/// The chunks a map holds, each as it was charted.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Chart {
    leaves: HashMap<ChunkId, Arc<Leaf>>,
}

impl Chart {
    /// Charts `leaf`, over what the chart held of its chunk.
    pub fn lay(&mut self, leaf: Arc<Leaf>) {
        self.leaves.insert(leaf.chunk, leaf);
    }

    pub fn leaf(&self, chunk: ChunkId) -> Option<&Arc<Leaf>> {
        self.leaves.get(&chunk)
    }

    pub fn leaves(&self) -> impl Iterator<Item = &Arc<Leaf>> {
        self.leaves.values()
    }

    /// Each tile a hub's hearth stood on as its chunk was charted.
    pub fn hearths(&self) -> impl Iterator<Item = Tile> + '_ {
        self.leaves.values().flat_map(|leaf| leaf.hearths())
    }

    pub fn len(&self) -> usize {
        self.leaves.len()
    }

    pub fn is_empty(&self) -> bool {
        self.leaves.is_empty()
    }

    fn leaf_of(&self, tile: Tile) -> Option<&Arc<Leaf>> {
        self.leaves.get(&loc_to_chunk(Qrz { q: tile.0, r: tile.1, z: 0 }))
    }

    /// The tiles charted of the column `tile`, from the highest down.
    fn column(&self, tile: Tile) -> &[Stand] {
        self.leaf_of(tile).and_then(|leaf| Some(&leaf.stands[leaf.column(place(leaf.chunk.center(), tile)?)])).unwrap_or(&[])
    }

    /// The open ground of the column `tile`, full or not, as charted; none
    /// where the chart does not hold it.
    pub fn ground(&self, tile: Tile) -> Option<Qrz> {
        self.column(tile).iter().find(|stand| stand.open()).map(|stand| Qrz { q: tile.0, r: tile.1, z: stand.z })
    }

    /// `tile` where the chart holds it and it is not full, or else the first
    /// tile a step from it that is not: where a way to something full, a
    /// hearth, ends.
    pub fn beside(&self, tile: Qrz) -> Option<Qrz> {
        let leaf = self.leaf_of((tile.q, tile.r))?;
        if leaf.stood(tile).is_some() {
            return Some(tile);
        }
        qrz::DIRECTIONS.iter().find_map(|d| {
            let (q, r) = (tile.q + d.q, tile.r + d.r);
            self.column((q, r)).iter().find(|stand| !stand.full && leaf.steps_between(stand.z, tile.z)).map(|stand| Qrz { q, r, z: stand.z })
        })
    }

    /// Whether the chart holds every step of `leg`: its ends inside the
    /// chunk reach each other there, and the step out of it is a walker's.
    /// A way found on one chart is tried on another by this.
    pub fn open(&self, leg: Leg) -> bool {
        let Some(leaf) = self.leaf_of((leg.from.q, leg.from.r)) else { return false };
        let (Some(from), Some(by)) = (leaf.stood(leg.from), leaf.stood(leg.by)) else { return false };
        leaf.parts[from] == leaf.parts[by]
            && (leg.by == leg.to || (leg.by.flat_distance(&leg.to) == 1 && leaf.steps_between(leg.by.z, leg.to.z) && self.node(leg.to).is_some()))
    }

    /// The tiles `leg` crosses, from its `from` to its `to`: a shortest
    /// walk inside its chunk, then the step out. Only the leg's ends
    /// where the chart no longer holds the walk.
    pub fn walk(&self, leg: Leg) -> Vec<Qrz> {
        let mut walk = self.leaf_of((leg.from.q, leg.from.r)).and_then(|leaf| leaf.walk(leg.from, leg.by)).unwrap_or_else(|| vec![leg.from, leg.by]);
        if leg.to != leg.by {
            walk.push(leg.to);
        }
        walk
    }

    /// The part of its chunk `tile` is of, where the chart holds it and it
    /// is not full.
    pub fn node(&self, tile: Qrz) -> Option<Node> {
        let leaf = self.leaf_of((tile.q, tile.r))?;
        Some((leaf.chunk, leaf.parts[leaf.stood(tile)?]?))
    }

    /// The gates out of `leaf`: for each of its parts and each part of a
    /// leaf beside it that a step joins, the one such step nearest the
    /// middle of the side the two chunks share, of those a way of the
    /// world's runs over where any does; by part, side and part come into.
    pub fn gates(&self, leaf: &Leaf) -> Vec<Gate> {
        let centre = leaf.chunk.center();
        let mut gates: HashMap<(u16, usize, u16), ((bool, i32, Tile, Tile), Gate)> = HashMap::new();
        for tile in centre.ring(CHUNK_RADIUS as u32).into_iter().map(|tile| (tile.q, tile.r)) {
            let Some(at) = place(centre, tile) else { continue };
            for d in qrz::DIRECTIONS.iter() {
                let onto = (tile.0 + d.q, tile.1 + d.r);
                let Some((next, there)) = self.leaf_of(onto).and_then(|next| Some((next, place(next.chunk.center(), onto)?))) else { continue };
                let Some(side) = side(leaf.chunk, next.chunk) else { continue };
                for (from, to) in leaf.column(at).flat_map(|from| next.column(there).map(move |to| (from, to))) {
                    let (Some(part), Some(into)) = (leaf.parts[from], next.parts[to]) else { continue };
                    let (here, stepped) = (leaf.stands[from], next.stands[to]);
                    if !leaf.steps_between(here.z, stepped.z) {
                        continue;
                    }
                    // Twice the tile less the two centres: how far it is from
                    // the middle of their side, with no half to round
                    let other = next.chunk.center();
                    let off = qrz::hex_distance((2 * tile.0, 2 * tile.1), (centre.q + other.q, centre.r + other.r));
                    let road = here.road && stepped.road;
                    let gate = Gate { part, side, into, by: Qrz { q: tile.0, r: tile.1, z: here.z }, onto: Qrz { q: onto.0, r: onto.1, z: stepped.z }, road, under: here.under };
                    let found = ((!road, off, tile, onto), gate);
                    gates.entry((part, side, into)).and_modify(|held| if found.0 < held.0 { *held = found }).or_insert(found);
                }
            }
        }
        let mut gates: Vec<Gate> = gates.into_values().map(|(_, gate)| gate).collect();
        gates.sort_unstable_by_key(|gate| (gate.part, gate.side, gate.into));
        gates
    }

    /// The way from `from` to `to` over what the chart holds, a leg to a
    /// chunk; empty where they are one tile. None where either is not a
    /// tile the chart holds open, or no way joins them on it. It crosses
    /// the chunks [`route`] gives over the chart's parts, by the world's own
    /// ways and round rough ground where that is not much further, and
    /// inside each takes the fewest steps to
    /// the gate out. The same chart gives the same way.
    pub fn way(&self, from: Qrz, to: Qrz) -> Option<Vec<Leg>> {
        let (start, goal) = (self.node(from)?, self.node(to)?);
        let mut gates: HashMap<ChunkId, Vec<Gate>> = HashMap::new();
        let next = |(chunk, part): Node| {
            let Some(leaf) = self.leaves.get(&chunk) else { return Vec::new() };
            let out = gates.entry(chunk).or_insert_with(|| self.gates(leaf));
            let onto = |gate: &Gate| {
                let beside = ChunkId(chunk.0 + SIDES[gate.side].0, chunk.1 + SIDES[gate.side].1);
                ((beside, gate.into), toll(gate.road, [leaf.rough, self.leaves[&beside].rough]))
            };
            out.iter().filter(|gate| gate.part == part).map(onto).collect()
        };
        let crossed = route(start, goal, next)?;
        let steps = |leaf: &Leaf, from: Qrz, to: Qrz| leaf.steps(from)[leaf.stood(to)?];
        let mut way = Vec::new();
        let mut at = from;
        for pair in crossed.windows(2) {
            let ((chunk, part), (next, into)) = (pair[0], pair[1]);
            let gate = gates.get(&chunk)?.iter().find(|gate| gate.part == part && side(chunk, next) == Some(gate.side) && gate.into == into)?;
            way.push(Leg { from: at, by: gate.by, to: gate.onto, steps: steps(self.leaves.get(&chunk)?, at, gate.by)? + 1 });
            at = gate.onto;
        }
        if at != to {
            way.push(Leg { from: at, by: to, to, steps: steps(self.leaves.get(&goal.0)?, at, to)? });
        }
        Some(way)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        chunk::calculate_visible_chunks,
        components::entity_type::{decorator::Decorator, EntityType},
    };

    /// The chunks within `reach` of the origin's, each tile's level and
    /// cover as `lies` says.
    fn ground(reach: u8, lies: impl Fn(i32, i32) -> (i32, common::Cover)) -> Map {
        let map = Map::new(qrz::Map::new(1.0, 0.8));
        for chunk in calculate_visible_chunks(ChunkId(0, 0), reach) {
            for (q, r) in chunk_tiles(chunk) {
                let (z, cover) = lies(q, r);
                map.insert(Qrz { q, r, z }, EntityType::Decorator(Decorator { cover, is_solid: true }));
            }
        }
        map
    }

    /// Every chunk within `reach` of the origin's, charted off `map`.
    fn charted(map: &Map, reach: u8) -> Chart {
        let mut chart = Chart::default();
        for chunk in calculate_visible_chunks(ChunkId(0, 0), reach) {
            chart.lay(Arc::new(Leaf::read(map, chunk, |_| Made::default()).expect("the map holds the chunk")));
        }
        chart
    }

    fn full() -> common::Cover {
        (0..common::TILE_SLOTS as usize).fold(common::Cover::NONE, |c, k| c.with_boulder(k))
    }

    fn centre(n: i32, m: i32) -> Tile {
        let centre = ChunkId(n, m).center();
        (centre.q, centre.r)
    }

    /// The way over the open ground of `chart` from one column to another.
    fn way(chart: &Chart, from: Tile, to: Tile) -> Option<Vec<Leg>> {
        chart.way(chart.ground(from)?, chart.ground(to)?)
    }

    /// A way's legs join end to end from its start to its goal, each
    /// within one chunk but for its last step, and the chart holds each.
    fn joined(chart: &Chart, way: &[Leg], from: Qrz, to: Qrz) {
        let mut at = from;
        for leg in way {
            assert_eq!(leg.from, at);
            assert_eq!(loc_to_chunk(leg.from), loc_to_chunk(leg.by));
            assert!(chart.open(*leg), "{leg:?}");
            let walk = chart.walk(*leg);
            assert_eq!((walk[0], walk[walk.len() - 1], walk.len() as u32), (leg.from, leg.to, leg.steps + 1), "{leg:?}");
            assert!(walk.windows(2).all(|step| step[0].flat_distance(&step[1]) == 1 && (step[0].z - step[1].z).abs() <= 1 && chart.node(step[1]).is_some()));
            at = leg.to;
        }
        assert_eq!(at, to);
    }

    /// [`joined`], from the open ground of one column to that of another.
    fn whole(chart: &Chart, way: &[Leg], from: Tile, to: Tile) {
        joined(chart, way, chart.ground(from).unwrap(), chart.ground(to).unwrap());
    }

    #[test]
    fn a_tiles_place_is_its_turn_among_its_chunks_tiles() {
        for chunk in [ChunkId(0, 0), ChunkId(3, -2)] {
            for (at, tile) in chunk_tiles(chunk).enumerate() {
                assert_eq!(place(chunk.center(), tile), Some(at));
            }
            assert_eq!(place(chunk.center(), centre(chunk.0 + 1, chunk.1)), None);
        }
    }

    /// Ground cut across by a ledge two levels high all along is joined for
    /// a body that jumps and for no walker, whichever chunk the ledge
    /// crosses.
    #[test]
    fn a_chart_joins_what_its_body_climbs() {
        for at in [4, 9, 10, 14] {
            for ledge in [1, 2, 3] {
                let laid = |climb: Climb| {
                    let mut chart = Chart::default();
                    for chunk in calculate_visible_chunks(ChunkId(0, 0), 2) {
                        let tiles = chunk_tiles(chunk).map(|(q, _)| (if q >= at { ledge } else { 0 }, false)).collect();
                        chart.lay(Arc::new(Leaf::climbed(chunk, tiles, Vec::new(), climb).unwrap()));
                    }
                    chart
                };
                for climb in [Climb::WALK, Climb::JUMP] {
                    let chart = laid(climb);
                    let way = way(&chart, (-6, 0), (22, -8));
                    assert_eq!(way.is_some(), ledge <= climb.levels, "{climb:?}, a ledge of {ledge} at {at}");
                    for leg in way.into_iter().flatten() {
                        assert!(chart.open(leg));
                        assert_eq!(chart.walk(leg).len() as u32, leg.steps + 1, "every step of it is walked");
                    }
                }
            }
        }
    }

    /// Over open ground a way crosses chunks, takes no fewer steps than
    /// the tiles between and not many more, and is the same every time.
    #[test]
    fn a_way_over_open_ground_runs_chunk_to_chunk() {
        let chart = charted(&ground(4, |_, _| (0, common::Cover::NONE)), 4);
        let (from, to) = (centre(-3, 1), centre(3, -2));
        let there = way(&chart, from, to).expect("open ground");
        whole(&chart, &there, from, to);
        let (steps, straight) = (there.iter().map(|leg| leg.steps).sum::<u32>(), qrz::hex_distance(from, to) as u32);
        assert!(there.len() > 3 && steps >= straight && steps < straight * 3 / 2, "{steps} steps over {straight} tiles");
        let back = reversed(&there);
        whole(&chart, &back, to, from);
        assert_eq!(back.iter().map(|leg| leg.steps).sum::<u32>(), steps, "home by the way it came, in as many steps");
        assert_eq!(reversed(&back), there);
        assert_eq!(way(&chart, from, to), Some(there));
        assert_eq!(way(&chart, from, from), Some(Vec::new()));
    }

    /// A way keeps to what is charted: it goes round a chunk the chart
    /// lacks, and there is none to a tile on no leaf.
    #[test]
    fn a_way_keeps_to_the_chart() {
        let map = ground(3, |_, _| (0, common::Cover::NONE));
        let mut chart = charted(&map, 3);
        chart.leaves.remove(&ChunkId(0, 0));
        let (from, to) = (centre(-2, 0), centre(2, 0));
        let round = way(&chart, from, to).expect("round the gap");
        whole(&chart, &round, from, to);
        assert!(round.iter().all(|leg| loc_to_chunk(leg.to) != ChunkId(0, 0)));
        assert_eq!(way(&chart, from, centre(0, 0)), None);
        assert_eq!(way(&chart, from, centre(9, 9)), None);
    }

    /// The chunks beside a chunk are each across from the one three on,
    /// and as near as two chunks lie.
    #[test]
    fn a_chunk_has_six_sides() {
        let here = ChunkId(4, -7);
        for (k, &(n, m)) in SIDES.iter().enumerate() {
            let beside = ChunkId(here.0 + n, here.1 + m);
            assert_eq!(side(here, beside), Some(k));
            assert_eq!(side(beside, here), Some((k + 3) % 6));
            assert_eq!(qrz::hex_distance(centre(here.0, here.1), centre(beside.0, beside.1)), 2 * CHUNK_RADIUS + 1);
        }
        assert_eq!(side(here, ChunkId(here.0 + 2, here.1)), None);
    }

    /// A cliff no walker climbs is gone round by its one gap, and with
    /// no gap there is no way.
    #[test]
    fn a_way_goes_round_a_cliff() {
        let high = |q: i32| if q > 0 { 6 } else { 0 };
        let ramp = |q: i32, r: i32| if (0..=6).contains(&q) && (20..=22).contains(&r) { q } else { high(q) };
        let (from, to) = (centre(-2, 0), centre(2, 0));

        let chart = charted(&ground(4, |q, r| (ramp(q, r), common::Cover::NONE)), 4);
        let up = way(&chart, from, to).expect("up the ramp");
        whole(&chart, &up, from, to);
        assert!(up.iter().map(|leg| leg.steps).sum::<u32>() > qrz::hex_distance(from, to) as u32);

        let sheer = charted(&ground(4, |q, _| (high(q), common::Cover::NONE)), 4);
        assert_eq!(way(&sheer, from, to), None);
    }

    /// Ground is rougher the more of it steps or is full, and a way goes
    /// round a rough chunk a walker could cross, where over smooth
    /// ground it goes straight through.
    #[test]
    fn a_way_goes_round_rough_ground() {
        let middle = |q: i32, r: i32| qrz::hex_distance((q, r), (0, 0)) <= CHUNK_RADIUS;
        let stepped = |q: i32, r: i32| (if middle(q, r) { q & 1 } else { 0 }, common::Cover::NONE);
        let strewn = |q: i32, r: i32| (0, if middle(q, r) && q % 3 == 0 && r % 3 == 0 { full() } else { common::Cover::NONE });
        let (from, to) = (centre(-2, 0), centre(2, 0));
        let through = |chart: &Chart| {
            let way = way(chart, from, to).expect("every chunk can be crossed");
            whole(chart, &way, from, to);
            way.iter().any(|leg| loc_to_chunk(leg.from) == ChunkId(0, 0))
        };

        let smooth = charted(&ground(3, |_, _| (0, common::Cover::NONE)), 3);
        let rough = charted(&ground(3, stepped), 3);
        let rough_of = |chart: &Chart| chart.leaf(ChunkId(0, 0)).unwrap().rough();
        assert_eq!(rough_of(&smooth), 0);
        assert!(rough_of(&charted(&ground(0, strewn), 0)) > 0);
        assert!(rough_of(&rough) > rough_of(&charted(&ground(0, |q, _| (q.div_euclid(4), common::Cover::NONE)), 0)), "more steps, rougher");
        assert!(through(&smooth));
        assert!(!through(&rough));
    }

    /// A map is what was charted: a wall raised since leaves its way as
    /// it was, and the ground as it lies now no longer holds the leg
    /// through it.
    #[test]
    fn a_way_charted_is_tried_on_the_ground_as_it_lies() {
        let (from, to) = (centre(-1, 0), centre(1, 0));
        let was = charted(&ground(1, |_, _| (0, common::Cover::NONE)), 1);
        let gone = way(&was, from, to).expect("open ground");

        // Every tile of the middle chunk's rim is filled
        let rim = |q: i32, r: i32| qrz::hex_distance((q, r), (0, 0)) == CHUNK_RADIUS;
        let now = charted(&ground(1, |q, r| (0, if rim(q, r) { full() } else { common::Cover::NONE })), 1);
        assert_eq!(way(&was, from, to).as_ref(), Some(&gone), "the map still shows the way");
        assert!(gone.iter().all(|&leg| was.open(leg)));
        assert!(gone.iter().any(|&leg| !now.open(leg)), "and the ground no longer gives it");
        assert_ne!(way(&now, from, to), Some(gone), "a map charted now goes another way");
    }

    /// A leaf comes back from the store as it was kept.
    #[test]
    fn a_leaf_is_recalled_as_it_was_kept() {
        let chunk = ChunkId(-4, 7);
        let map = Map::new(qrz::Map::new(1.0, 0.8));
        for (at, (q, r)) in chunk_tiles(chunk).enumerate() {
            let cover = if at % 5 == 0 { full() } else { common::Cover::NONE };
            map.insert(Qrz { q, r, z: 900 + (at as i32 % 7) - 3 }, EntityType::Decorator(Decorator { cover, is_solid: true }));
        }
        for (at, (q, r)) in chunk_tiles(chunk).enumerate().filter(|(at, _)| at % 3 == 0) {
            under(&map, (q, r), 870 + at as i32 % 2, if at % 2 == 0 { full() } else { common::Cover::NONE });
        }
        let leaf = Leaf::read(&map, chunk, |tile| Made { road: tile.q % 2 == 0, bored: tile.r % 2 == 0 }).unwrap();
        assert_eq!(leaf.stands().filter(|(_, stand)| stand.under).count(), CHUNK_TILES.div_ceil(3));
        assert_eq!(Leaf::recalled(chunk, &leaf.kept()), Some(leaf.clone()));
        assert_eq!(Leaf::recalled(chunk, &leaf.kept()[1..]), None);
        let hollow = leaf.shown(None, |_, stand| stand.under).unwrap();
        assert_eq!(Leaf::recalled(chunk, &hollow.kept()), Some(hollow), "what is under rock is kept with no open ground over it");
    }

    /// A wood is drawn and a crag is not, though either is full; of what is under
    /// rock only what is hollowed out of it is drawn; and a leaf kept before that
    /// was told has all of it drawn.
    #[test]
    fn a_crag_and_the_ground_under_a_brow_are_not_drawn() {
        let chunk = ChunkId(0, 0);
        let wood = (0..common::SITES.len()).fold(common::Cover::NONE, |cover, k| if cover.has_room(k, common::Content::Pine) { cover.with(k, common::Content::Pine) } else { cover });
        let map = ground(0, |q, _| (20, match q { 1 => full(), 2 => wood, _ => common::Cover::NONE }));
        for q in -4..0 {
            under(&map, (q, 0), 0, common::Cover::NONE);
        }
        let leaf = Leaf::read(&map, chunk, |tile| Made { road: false, bored: tile.z == 0 && tile.q < -2 }).unwrap();
        let tiles: Vec<Tile> = chunk_tiles(chunk).collect();
        for (at, stand) in leaf.stands() {
            let q = tiles[at].0;
            assert_eq!((stand.full, stand.drawn), if stand.under { (false, q < -2) } else { (q == 1 || q == 2, q == 2) }, "{q}");
        }
        let kept = leaf.kept();
        let before = Leaf::recalled(chunk, &kept[..kept.len() - BITS_KEPT]).expect("a leaf kept before still reads");
        assert!(before.stands().zip(leaf.stands()).all(|((_, was), (_, now))| was.drawn == (was.full || was.under) && Stand { drawn: now.drawn, ..was } == now));
    }

    /// A bridge is a way of its own over the ground it goes over, seen from the open with that and
    /// charted over with it, and kept; and what it stands on is full.
    #[test]
    fn a_bridge_is_a_way_over_what_it_crosses() {
        let chunk = ChunkId(0, 0);
        let sea = |q: i32| if q.abs() >= 7 { 5 } else if q.abs() == 6 { 0 } else { -12 };
        let map = ground(0, |q, _| (sea(q), common::Cover::NONE));
        let shores = |leaf: &Leaf| [-8, 8].map(|q| leaf.parts[leaf.stood(Qrz { q, r: -q / 2, z: 5 }).unwrap()]);
        let before = Leaf::read(&map, chunk, |_| Made::default()).unwrap();
        assert_ne!(shores(&before)[0], shores(&before)[1], "the sea parts them");
        for q in -6..=6 {
            for r in [-q / 2 - 1, -q / 2, -q / 2 + 1] {
                map.deck(Qrz { q, r, z: 5 }, 0, EntityType::Decorator(Decorator::default()));
            }
        }
        let leaf = Leaf::read(&map, chunk, |_| Made::default()).unwrap();
        assert_eq!(shores(&leaf)[0], shores(&leaf)[1], "the bridge joins them");
        assert_eq!(leaf.stands().filter(|(_, stand)| stand.deck).count(), 3 * 13);
        assert!(leaf.stands().filter(|(_, stand)| stand.deck).all(|(_, stand)| stand.road && !stand.full && !stand.under && !stand.open()));
        let under = |z: i32| leaf.stands().filter(|&(at, stand)| stand.z == z && leaf.column(at).len() > 1).map(|(_, stand)| stand.full).collect::<HashSet<bool>>();
        assert_eq!((under(0), under(-12)), (HashSet::from([true]), HashSet::from([false])), "what it stands on is full, and what it goes over is not");
        assert_eq!(Leaf::recalled(chunk, &leaf.kept()), Some(leaf.clone()));

        let open = |_: Qrz, stand: Stand| !stand.under;
        assert_eq!(leaf.shown(Some(&before), open), Some(leaf.clone()), "a map carried past since it was built has it");
        assert_eq!(before.shown(Some(&leaf), open), Some(before.clone()), "and one carried past where it is gone has not");
    }

    /// A leaf holds each hearth that stood as it was charted, keeps them,
    /// and is another leaf once one is laid or gone.
    #[test]
    fn a_leaf_holds_the_hearths_that_stood() {
        let hearth = common::building::Construct { kind: common::building::Kind::Hearth, of: common::Material::Sandstone }.raised(common::Cover::NONE).expect("open ground takes a hearth");
        let (bare, laid) = (ground(0, |_, _| (0, common::Cover::NONE)), ground(0, |q, r| (0, if (q, r) == (3, -2) { hearth } else { common::Cover::NONE })));
        let (was, now) = (Leaf::read(&bare, ChunkId(0, 0), |_| Made::default()).unwrap(), Leaf::read(&laid, ChunkId(0, 0), |_| Made::default()).unwrap());
        assert_eq!((was.hearths().count(), now.hearths().collect::<Vec<_>>()), (0, vec![(3, -2)]));
        assert_ne!(was, now);
        assert_eq!(Leaf::recalled(ChunkId(0, 0), &now.kept()), Some(now.clone()));
        assert!(!Leaf::unmarked(&was.kept()) && Leaf::unmarked(&was.kept()[..GROUND_KEPT]));
        assert_eq!(Leaf::recalled(ChunkId(0, 0), &now.kept()[..GROUND_KEPT]).map(|bare| bare.hearths().count()), Some(0), "kept with nothing said of hearths, it has none");
        assert_eq!(Leaf::recalled(ChunkId(0, 0), &now.kept()[..GROUND_KEPT + 4]), Some(now.clone()), "and kept with nothing said of floors or ways, it has none");
        assert_eq!(was.marked([(3, -2), (400, 400)].into_iter()).hearths().collect::<Vec<_>>(), vec![(3, -2)]);
        let mut chart = Chart::default();
        chart.lay(Arc::new(now));
        assert_eq!(chart.hearths().collect::<Vec<_>>(), vec![(3, -2)]);
    }

    /// A chart says how each tile it holds lay, and nothing of one it
    /// does not.
    #[test]
    fn a_chart_says_how_a_tile_lay() {
        let chart = charted(&ground(0, |q, r| (q - r, if (q, r) == (2, 1) { full() } else { common::Cover::NONE })), 0);
        let (full, open) = (Qrz { q: 2, r: 1, z: 1 }, Qrz { q: -3, r: 4, z: -7 });
        assert_eq!((chart.ground((2, 1)), chart.node(full)), (Some(full), None));
        assert_eq!((chart.ground((-3, 4)), chart.node(open).is_some()), (Some(open), true));
        assert_eq!(chart.ground(centre(1, 0)), None);
    }

    /// A way to something full ends beside it.
    #[test]
    fn a_full_tile_is_come_beside() {
        let chart = charted(&ground(1, |q, r| (0, if (q, r) == (0, 0) { full() } else { common::Cover::NONE })), 1);
        let (shut, off) = (Qrz::default(), chart.ground(centre(1, 0)).unwrap());
        assert_eq!(chart.way(off, shut), None);
        let beside = chart.beside(shut).expect("open ground round it");
        assert_eq!(beside.flat_distance(&shut), 1);
        assert!(chart.way(off, beside).is_some());
        assert_eq!(chart.beside(off), Some(off));
    }

    /// Stands a floor at `z` under the ground of the column `at`, with
    /// headroom over it.
    fn under(map: &Map, at: Tile, z: i32, cover: common::Cover) {
        let floor = common::grid::Floor { ground: common::grid::Ground::level(z), roof: common::grid::Ground::level(z + common::grid::HEADROOM), water: None };
        map.insert_under(at.0, at.1, floor, EntityType::Decorator(Decorator { cover, is_solid: true }));
    }

    /// A hill no walker climbs across the middle of the ground, some chunks
    /// wide, and a tunnel through it on the level of the ground round it.
    fn tunnelled(cover: impl Fn(i32) -> common::Cover) -> Map {
        let hill = |q: i32| (-20..=20).contains(&q);
        let map = ground(4, |q, _| (if hill(q) { 30 } else { 0 }, common::Cover::NONE));
        for q in (-40..=40).filter(|&q| hill(q)) {
            under(&map, (q, -q.div_euclid(2)), 0, cover(q));
        }
        map
    }

    /// A way goes through a hill by the tunnel under it, as the ground over
    /// it is left where it is; a tunnel shut lets nothing through.
    #[test]
    fn a_way_goes_through_a_hill_by_its_tunnel() {
        let (from, to) = (centre(-3, 1), centre(3, -2));
        let chart = charted(&tunnelled(|_| common::Cover::NONE), 4);
        let through = way(&chart, from, to).expect("through the hill");
        whole(&chart, &through, from, to);
        let inside: Vec<Qrz> = through.iter().flat_map(|leg| chart.walk(*leg)).filter(|tile| tile.q == 0).collect();
        assert!(!inside.is_empty() && inside.iter().all(|tile| tile.z == 0 && chart.ground((tile.q, tile.r)).unwrap().z == 30));
        let (floor, over) = (Qrz { q: 0, r: 0, z: 0 }, Qrz { q: 0, r: 0, z: 30 });
        assert_ne!(chart.node(floor), chart.node(over));
        assert_eq!(chart.way(chart.ground(from).unwrap(), over), None, "no way leads up the hill");

        let shut = charted(&tunnelled(|q| if q == 3 { full() } else { common::Cover::NONE }), 4);
        assert_eq!(way(&shut, from, to), None);
        assert!(through.iter().any(|&leg| !shut.open(leg)), "and one found before is no longer open");
    }

    /// Two tunnels one over the other, joined nowhere, are two parts: a
    /// way in the one never comes out in the other.
    #[test]
    fn a_way_in_one_tunnel_is_in_no_other() {
        let map = ground(1, |_, _| (60, common::Cover::NONE));
        for q in -9..=9 {
            under(&map, (q, 0), 30, common::Cover::NONE);
            under(&map, (0, q), 10, common::Cover::NONE);
        }
        let chart = charted(&map, 1);
        let ends = |z: i32, a: Tile, b: Tile| (Qrz { q: a.0, r: a.1, z }, Qrz { q: b.0, r: b.1, z });
        let ((west, east), (north, south)) = (ends(30, (-9, 0), (9, 0)), ends(10, (0, -9), (0, 9)));
        for (a, b) in [(west, east), (north, south)] {
            joined(&chart, &chart.way(a, b).expect("along it"), a, b);
        }
        assert_eq!(chart.way(west, south), None);
    }

    /// A way keeps to the world's own ways through rough ground, and
    /// crosses from chunk to chunk on them.
    #[test]
    fn a_way_keeps_to_the_worlds_ways() {
        // Rough ground, and a way over it that goes a chunk's width round
        let map = ground(4, |q, r| ((q + 2 * r).rem_euclid(3).min(1), common::Cover::NONE));
        let (from, to) = (centre(-2, 0), centre(2, 0));
        let bend = centre(0, 1);
        let near = |tile: Qrz, a: Tile, b: Tile| qrz::hex_distance((tile.q, tile.r), a) + qrz::hex_distance((tile.q, tile.r), b) <= qrz::hex_distance(a, b) + 3;
        let road = |tile: Qrz| near(tile, from, bend) || near(tile, bend, to);
        let laid = |road: &dyn Fn(Qrz) -> bool| {
            let mut chart = Chart::default();
            for chunk in calculate_visible_chunks(ChunkId(0, 0), 4) {
                chart.lay(Arc::new(Leaf::read(&map, chunk, |tile| Made { road: road(tile), bored: false }).unwrap()));
            }
            chart
        };
        let on = |chart: &Chart| {
            let way = way(chart, from, to).expect("a way");
            whole(chart, &way, from, to);
            way.iter().filter(|leg| leg.by != leg.to).all(|leg| road(leg.by) && road(leg.to))
        };
        assert!(on(&laid(&road)));
        assert!(!on(&laid(&|_| false)));
    }

    /// A map shown a chunk's open ground holds none of what is under it, and
    /// shown some of its floors holds those beside what it held; what it held
    /// stays as it was until it is shown it again.
    #[test]
    fn a_leaf_holds_what_it_was_shown() {
        let chunk = ChunkId(0, 0);
        let map = ground(0, |_, _| (20, common::Cover::NONE));
        for q in -5..=5 {
            under(&map, (q, 0), 0, common::Cover::NONE);
        }
        let lies = Leaf::read(&map, chunk, |_| Made::default()).unwrap();
        let floors = |leaf: &Leaf| leaf.stands().filter(|(_, stand)| stand.under).count();
        let open = lies.shown(None, |_, stand| !stand.under).unwrap();
        assert_eq!((open.stands().count(), floors(&open)), (CHUNK_TILES, 0));
        let some = lies.shown(Some(&open), |tile, stand| stand.under && tile.q <= 0).unwrap();
        assert_eq!((some.stands().count(), floors(&some)), (CHUNK_TILES + 6, 6));
        assert_eq!(lies.shown(Some(&some), |tile, stand| stand.under && tile.q > 0), Some(lies.clone()), "shown the rest it holds all");
        let alone = lies.shown(None, |_, stand| stand.under).unwrap();
        assert_eq!((alone.stands().count(), alone.main()), (11, None));
        assert_eq!(lies.shown(None, |_, _| false), None);

        map.insert(Qrz { q: 0, r: 0, z: 0 }, EntityType::Decorator(Decorator { cover: full(), is_solid: true }));
        let now = Leaf::read(&map, chunk, |_| Made::default()).unwrap();
        assert_eq!(now.shown(Some(&lies), |_, stand| !stand.under), Some(lies.clone()), "a floor filled since is not seen from over it");
        assert_eq!(now.shown(Some(&lies), |_, stand| stand.under), Some(now.clone()));
    }
}
