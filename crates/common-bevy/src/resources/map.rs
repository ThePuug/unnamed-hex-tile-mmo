use bevy::{platform::hash::FixedHasher, prelude::*};
use dashmap::DashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use common::corner::Bends;
pub use common::grid::Floor;
use qrz::{self, Convert, Qrz};

use crate::{
    chunk::{ChunkId, loc_to_chunk},
    components::entity_type::*,
    outline::Outline,
};

/// The tiles' own tables. Their keys are places and come from the world, so
/// they are hashed for speed: every step, every mesh and every chunk laid is
/// some hundreds of looks into them.
type Shards<K, V> = DashMap<K, V, FixedHasher>;
type HashMap<K, V> = std::collections::HashMap<K, V, FixedHasher>;

/// A circle a walker goes round, of a den's piece: its centre from the
/// centre of its den's tile, `anchor`, in world units along the ground, its
/// radius, and how high what stands in it rises.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Solid {
    pub anchor: (i32, i32),
    pub offset: Vec2,
    pub radius: f32,
    pub height: f32,
}

/// How far past a solid's circle a walker standing in a tile may stand
/// from the tile's centre: as far out as a corner is bent and a walker's
/// half-width, with room to spare.
const SOLID_REACH: f32 = common::grid::HEX_RADIUS + common::corner::Bend::MOST + 0.35;

/// A tile open to the sky as its chunk brings it: its ground, what it is and the water over it.
pub type Sky = (common::grid::Ground, EntityType, Option<common::grid::Water>);

/// A tile under another as its chunk brings it: the place of its column among the chunk's
/// ([`crate::chunk::chunk_tiles`]), how it lies there and what it is.
pub type Under = (u16, Floor, EntityType);

/// A tile of a bridge's deck as its chunk brings it: the place of its column, its surface and what
/// it is.
pub type Decked = (u16, common::grid::Ground, EntityType);

/// The levels of the tiles in one column, one under another: the open
/// ground on top and whatever lies under it, highest first, and beside
/// those the decks of bridges over any of them. A column
/// with nothing under its top and no deck keeps no list. And where its corners stand,
/// one plan for every tile of it.
#[derive(Clone)]
struct Column {
    top: i32,
    under: Vec<i32>,
    decks: Vec<i32>,
    bends: Bends,
}

impl Column {
    fn of(top: i32, bends: Bends) -> Self {
        Column { top, under: Vec::new(), decks: Vec::new(), bends }
    }

    /// The levels of its rock, highest first: the ground, whatever players
    /// built over it.
    fn ground(&self) -> impl Iterator<Item = i32> + '_ {
        std::iter::once(self.top).chain(self.under.iter().copied())
    }

    /// The levels of the tiles a body may be on, highest first: its decks,
    /// and its ground but what lies nearer under a deck than anything goes,
    /// which the deck stands on.
    fn levels(&self) -> impl Iterator<Item = i32> + '_ {
        let clear = |level: &i32| !self.decks.iter().any(|deck| (0..=common::grid::HEADROOM).contains(&(deck - level)));
        let (mut decks, mut ground) = (self.decks.iter().copied().peekable(), self.ground().filter(clear).peekable());
        std::iter::from_fn(move || if decks.peek() > ground.peek() { decks.next() } else { ground.next() })
    }

    /// Stands a tile at `z`, and gives the levels of those it takes the
    /// place of: any no further from it than the headroom, which is the
    /// rock under the one or the air over the other.
    fn put(&mut self, z: i32) -> Vec<i32> {
        let near = |level: &i32| (level - z).abs() <= common::grid::HEADROOM;
        let gone: Vec<i32> = self.ground().filter(|level| *level != z && near(level)).collect();
        let mut levels: Vec<i32> = self.ground().filter(|level| !near(level)).chain([z]).collect();
        levels.sort_unstable_by(|a, b| b.cmp(a));
        self.top = levels[0];
        self.under = levels.split_off(1);
        gone
    }

    /// The column without the tile at `z`, none where that was its last.
    fn without(&self, z: i32) -> Option<Column> {
        let mut levels = self.ground().filter(|&level| level != z);
        let top = levels.next()?;
        Some(Column { top, under: levels.collect(), decks: self.decks.iter().copied().filter(|&deck| deck != z).collect(), bends: self.bends })
    }
}

/// The tiles held, by column and by chunk.
///
/// A tile is a point, `(q, r, z)`, and a column `(q, r)` may hold several,
/// one under another: the ground open to the sky and the floors of what
/// is hollow beneath it. Whether one tile is stepped to from another is
/// the walk between their levels (`common::grid::walked`), whichever
/// columns they stand in.
///
/// The deck of a bridge ([`Map::deck`]) is such a tile and no rock. What
/// asks by a height meets it as it does a floor ([`Map::stood`],
/// [`Map::column`]). What asks for the ground, the open ground or what is
/// hollow under it, is told of that alone: a bridge neither shades the
/// land nor is drawn as it.
///
/// `flat` answers which tiles a column holds in one shard probe, the hot
/// path of physics; `chunks` holds what each tile is, by chunk, for
/// meshing and for evicting a chunk tile by tile. Each tile's surface, the
/// rock over it and the water on it are kept beside them.
///
/// A clone shares what the map holds.
#[derive(Clone, Resource)]
pub struct Map {
    radius: f32,
    rise: f32,
    /// Each column's levels: single shard probe, no chunk derivation.
    flat: Arc<Shards<(i32, i32), Column>>,
    /// Flooded tiles only: the water over each, its surface and the way it
    /// runs. A tile absent here is dry.
    water: Arc<Shards<(i32, i32, i32), common::grid::Water>>,
    /// How far each tile's surface runs from its level
    /// (`common::grid::Ground::fine`), where it is off it at all.
    fine: Arc<Shards<(i32, i32, i32), i8>>,
    /// Where the rock over a tile begins, for each tile with another over
    /// it in its column.
    roofs: Arc<Shards<(i32, i32, i32), common::grid::Ground>>,
    /// Chunk-sharded storage for mesh generation and EntityType lookups.
    chunks: Arc<Shards<ChunkId, HashMap<(i32, i32, i32), EntityType>>>,
    changed: Arc<AtomicBool>,
    revision: Arc<std::sync::atomic::AtomicU64>,
    /// The dens' circles, each under every tile a walker in which may meet
    /// it, and the tiles each den's are under, by its tile.
    solids: Arc<Shards<(i32, i32), Vec<Solid>>>,
    solid_tiles: Arc<Shards<(i32, i32), Vec<(i32, i32)>>>,
    /// The grid's geometry: conversion, vertices, faces.
    geo: Arc<qrz::Map>,
}

impl Map {
    /// An empty map on the grid `map` describes.
    pub fn new(map: qrz::Map) -> Map {
        Map {
            radius: map.radius(),
            rise: map.rise(),
            flat: Arc::default(),
            water: Arc::default(),
            fine: Arc::default(),
            roofs: Arc::default(),
            chunks: Arc::default(),
            changed: Arc::new(AtomicBool::new(false)),
            revision: Arc::default(),
            solids: Arc::default(),
            solid_tiles: Arc::default(),
            geo: Arc::new(map),
        }
    }

    /// Stands a tile at `qrz`, in place of any in its column within the
    /// headroom of it (`common::grid::HEADROOM`) and beside the rest. A tile
    /// of a deck already there is `typ` from then on.
    pub fn insert(&self, qrz: Qrz, typ: EntityType) {
        let gone = match self.flat.entry((qrz.q, qrz.r)) {
            dashmap::Entry::Occupied(column) if column.get().decks.contains(&qrz.z) => Vec::new(),
            dashmap::Entry::Occupied(mut column) => column.get_mut().put(qrz.z),
            dashmap::Entry::Vacant(none) => {
                none.insert(Column::of(qrz.z, Bends::default()));
                Vec::new()
            }
        };
        let chunk = loc_to_chunk(qrz);
        for z in gone {
            self.forget((qrz.q, qrz.r, z), chunk);
        }
        self.chunks.entry(chunk).or_default().insert((qrz.q, qrz.r, qrz.z), typ);
        self.touch();
    }

    /// Set or clear the water over a tile: the level it stands at, or the
    /// surface that level's height runs through, or that and the way it
    /// runs. Independent of `insert`, so a tile's ground and its water may
    /// arrive in either order.
    pub fn set_water(&self, tile: Qrz, water: Option<impl Into<common::grid::Water>>) {
        match water {
            Some(w) => { self.water.insert((tile.q, tile.r, tile.z), w.into()); }
            None => { self.water.remove(&(tile.q, tile.r, tile.z)); }
        }
        self.touch();
    }

    /// Set how far a tile's surface runs from its level. Independent of
    /// `insert`, as its water is.
    pub fn set_fine(&self, qrz: Qrz, fine: i8) {
        match fine {
            0 => { self.fine.remove(&(qrz.q, qrz.r, qrz.z)); }
            fine => { self.fine.insert((qrz.q, qrz.r, qrz.z), fine); }
        }
        self.touch();
    }

    /// Stands `floor` under another tile in the column `(q, r)`, as
    /// [`insert`] does the open ground: the rock over it is the mass the
    /// tile above it is the top of.
    ///
    /// [`insert`]: Map::insert
    pub fn insert_under(&self, q: i32, r: i32, floor: Floor, typ: EntityType) {
        let qrz = Qrz { q, r, z: floor.ground.z };
        self.insert(qrz, typ);
        self.roofs.insert((qrz.q, qrz.r, qrz.z), floor.roof);
        self.set_fine(qrz, floor.ground.fine);
        self.set_water(qrz, floor.water);
    }

    /// Lays a bridge's deck over the column of `tile`, its surface `fine` off
    /// that level, where the map holds the column: the ground there stays as
    /// it is.
    pub fn deck(&self, tile: Qrz, fine: i8, typ: EntityType) {
        if !self.flat.contains_key(&(tile.q, tile.r)) {
            return;
        }
        self.chunks.entry(loc_to_chunk(tile)).or_default().insert((tile.q, tile.r, tile.z), typ);
        self.set_fine(tile, fine);
        if let Some(mut column) = self.flat.get_mut(&(tile.q, tile.r)).filter(|column| !column.decks.contains(&tile.z)) {
            column.decks.push(tile.z);
            column.decks.sort_unstable_by(|a, b| b.cmp(a));
        }
        self.touch();
    }

    /// Whether the tile at `tile` is a bridge's deck.
    pub fn decked(&self, tile: Qrz) -> bool {
        self.flat.get(&(tile.q, tile.r)).is_some_and(|column| column.decks.contains(&tile.z))
    }

    /// Lays the tiles of `chunk`, those open to the sky in the order of its columns
    /// ([`crate::chunk::chunk_tiles`]), in place of whatever its columns held.
    ///
    /// What is read on other threads finds each column whole or not there, or it takes ground whose
    /// hollows are still to come for solid: a column is found by its levels, so they are the last
    /// of it to be put in, and the first to be taken out ([`Map::remove_chunk`]).
    pub fn lay(&self, chunk: ChunkId, tiles: &[Sky], under: &[Under], bends: &[(u16, Bends)], decks: &[Decked]) {
        let mut floors: Vec<Vec<(Floor, EntityType)>> = vec![Vec::new(); tiles.len()];
        for &(place, floor, typ) in under {
            if let Some(column) = floors.get_mut(place as usize) {
                column.push((floor, typ));
            }
        }
        let mut bent = vec![Bends::default(); tiles.len()];
        for &(place, bends) in bends {
            if let Some(column) = bent.get_mut(place as usize) {
                *column = bends;
            }
        }
        for (at, (((q, r), &(ground, typ, water)), (floors, bends))) in crate::chunk::chunk_tiles(chunk).zip(tiles).zip(floors.into_iter().zip(bent)).enumerate() {
            let sky = (Floor { ground, roof: ground, water }, typ);
            let mut column = Column::of(ground.z, bends);
            for (floor, _) in &floors {
                column.put(floor.ground.z);
            }
            let mut stood: Vec<i32> = column.ground().collect();
            for (floor, typ) in std::iter::once(sky).chain(floors).filter(|(floor, _)| stood.contains(&floor.ground.z)) {
                let tile = (q, r, floor.ground.z);
                self.chunks.entry(chunk).or_default().insert(tile, typ);
                match floor.ground.fine {
                    0 => { self.fine.remove(&tile); }
                    fine => { self.fine.insert(tile, fine); }
                }
                match floor.water {
                    Some(water) => { self.water.insert(tile, water); }
                    None => { self.water.remove(&tile); }
                }
                if tile.2 != column.top {
                    self.roofs.insert(tile, floor.roof);
                }
            }
            for &(_, deck, typ) in decks.iter().filter(|(place, ..)| *place as usize == at) {
                self.chunks.entry(chunk).or_default().insert((q, r, deck.z), typ);
                self.fine.insert((q, r, deck.z), deck.fine);
                column.decks.push(deck.z);
                stood.push(deck.z);
            }
            column.decks.sort_unstable_by(|a, b| b.cmp(a));
            let before = self.flat.insert((q, r), column);
            for z in before.iter().flat_map(|column| column.ground().chain(column.decks.iter().copied())).filter(|z| !stood.contains(z)) {
                self.forget((q, r, z), chunk);
            }
        }
        self.touch();
    }

    /// Lets go of all that is kept of a tile beside its column's levels.
    fn forget(&self, tile: (i32, i32, i32), chunk: ChunkId) {
        if let Some(mut bucket) = self.chunks.get_mut(&chunk) {
            bucket.remove(&tile);
        }
        self.unlie(&tile);
    }

    /// Lets go of a tile's surface, the rock over it and the water on it.
    fn unlie(&self, tile: &(i32, i32, i32)) {
        self.fine.remove(tile);
        self.roofs.remove(tile);
        self.water.remove(tile);
    }

    /// Stands the corners of the column `(q, r)` where `bends` has them,
    /// at its hexagon's until then. Nothing where the map holds no tile of
    /// it.
    pub fn set_bends(&self, q: i32, r: i32, bends: Bends) {
        let bent = self.flat.get_mut(&(q, r)).is_some_and(|mut column| std::mem::replace(&mut column.bends, bends) != bends);
        if bent {
            self.touch();
        }
    }

    /// Where the corners of the column `(q, r)` stand off its hexagon's:
    /// nowhere for one the map does not hold.
    pub fn bends_at(&self, q: i32, r: i32) -> Bends {
        self.flat.get(&(q, r)).map_or(Bends::default(), |column| column.bends)
    }

    /// The outline of the column of `tile`, its middle given from that of
    /// the tile `from`, as a tile difference: exact however far out.
    pub fn outline(&self, from: Qrz, tile: Qrz) -> Outline {
        let middle: Vec3 = self.convert(Qrz { q: tile.q - from.q, r: tile.r - from.r, z: 0 });
        Outline::new(middle.xz(), self.bends_at(tile.q, tile.r))
    }

    /// The tile a place lies in, given as an offset from the middle of
    /// `from`: the one whose hexagon it is in, or where a side of that is
    /// bent in short of the place, the one across it.
    pub fn tile_at(&self, from: Qrz, offset: Vec3) -> Qrz {
        let mut tile = from + self.convert(offset);
        // A corner slides along the sides that meet at it, so a place is
        // no further than the tiles round its hexagon.
        for _ in 0..2 {
            if self.bends_at(tile.q, tile.r).is_none() {
                break;
            }
            let Some((q, r)) = self.outline(from, tile).beyond(offset.xz()) else { break };
            tile = tile + Qrz { q, r, z: 0 };
        }
        tile
    }

    /// Whether the tile at `tile` is its column's ground open to the sky.
    pub fn open(&self, tile: Qrz) -> bool {
        self.flat.get(&(tile.q, tile.r)).is_some_and(|column| column.top == tile.z)
    }

    /// Whether rock lies over the tile at `tile`.
    pub fn under_rock(&self, tile: Qrz) -> bool {
        self.flat.get(&(tile.q, tile.r)).is_some_and(|column| column.top > tile.z)
    }

    /// Where what lies over the tile at `tile` begins, rock or a bridge's
    /// deck, its level and the
    /// height it runs through, none where the tile is open to the sky.
    pub fn roof_over(&self, tile: Qrz) -> Option<common::grid::Ground> {
        let column = self.flat.get(&(tile.q, tile.r))?;
        self.roofed(&column, tile)
    }

    fn roofed(&self, column: &Column, tile: Qrz) -> Option<common::grid::Ground> {
        // Over a deck lies the rock that is over what it goes over
        let floor = if column.decks.contains(&tile.z) { column.ground().find(|&level| level < tile.z) } else { Some(tile.z) };
        let rock = floor.filter(|&floor| floor != column.top).and_then(|floor| self.roofs.get(&(tile.q, tile.r, floor)).map(|roof| *roof));
        let deck = column.decks.iter().copied().filter(|&deck| deck > tile.z).min().map(|z| self.ground_of(Qrz { z, ..tile }));
        // A deck is no thicker than it takes to be a wall to feet at its own level
        let deck = deck.map(|deck| common::grid::Ground { z: deck.z - 1, ..deck });
        [rock, deck].into_iter().flatten().min_by_key(|roof| roof.z)
    }

    /// Where the rock over the highest of the tiles under a column's open
    /// ground begins, none where nothing is hollow there: whatever is lower
    /// in the column than that is under rock.
    pub fn highest_roof(&self, q: i32, r: i32) -> Option<common::grid::Ground> {
        let z = *self.flat.get(&(q, r))?.under.first()?;
        self.roofs.get(&(q, r, z)).map(|roof| *roof)
    }

    /// The ground open to the sky in a column: its level and the height
    /// its surface runs through. What the surface is drawn and walked
    /// through; whether a tile may be entered reads the level alone.
    pub fn ground_at(&self, q: i32, r: i32) -> Option<common::grid::Ground> {
        let z = self.flat.get(&(q, r))?.top;
        Some(self.ground_of(Qrz { q, r, z }))
    }

    /// The ground of the tile at `tile`: its level and the height its
    /// surface runs through.
    pub fn ground_of(&self, tile: Qrz) -> common::grid::Ground {
        common::grid::Ground { z: tile.z, fine: self.fine.get(&(tile.q, tile.r, tile.z)).map_or(0, |f| *f) }
    }

    /// Stands the circles of the den on tile `anchor` in place of any it
    /// stood before, none for a den gone: each its centre from the tile's
    /// centre, its radius and its height. Each is kept under every tile a
    /// walker in which may meet it, so a walker reads only its own tile's.
    pub fn set_solids(&self, anchor: (i32, i32), circles: &[(Vec2, f32, f32)]) {
        if let Some((_, tiles)) = self.solid_tiles.remove(&anchor) {
            for tile in tiles {
                if let Some(mut held) = self.solids.get_mut(&tile) {
                    held.retain(|s| s.anchor != anchor);
                }
                self.solids.remove_if(&tile, |_, held| held.is_empty());
            }
        }
        let home = Qrz { q: anchor.0, r: anchor.1, z: 0 };
        let mut tiles = Vec::new();
        for &(offset, radius, height) in circles {
            let solid = Solid { anchor, offset, radius, height };
            let reach = radius + SOLID_REACH;
            let centre = self.convert(Vec3::new(offset.x, 0.0, offset.y));
            let rings = (reach / (self.radius * 3f32.sqrt())).ceil() as u32 + 1;
            for tile in (0..=rings).flat_map(|k| centre.ring(k)) {
                if self.convert(tile).xz().distance(offset) > reach {
                    continue;
                }
                let key = (home.q + tile.q, home.r + tile.r);
                self.solids.entry(key).or_default().push(solid);
                tiles.push(key);
            }
        }
        if !tiles.is_empty() {
            tiles.sort_unstable();
            tiles.dedup();
            self.solid_tiles.insert(anchor, tiles);
        }
    }

    /// The dens' circles a walker standing in tile `(q, r)` may meet.
    pub fn solids_at(&self, q: i32, r: i32) -> Vec<Solid> {
        self.solids.get(&(q, r)).map_or(Vec::new(), |held| held.clone())
    }

    /// Every column's open ground held, as `(q, r, z)`, in no order.
    pub fn heights(&self) -> Vec<(i32, i32, i32)> {
        self.flat.iter().map(|e| (e.key().0, e.key().1, e.value().top)).collect()
    }

    /// The level water stands at over a column's open ground, or None
    /// where it is dry: what it covers and what is wet are the level's.
    pub fn water_at(&self, q: i32, r: i32) -> Option<i32> {
        self.water_running_at(q, r).map(|w| w.surface.z)
    }

    /// The water over a column's open ground whole: its surface and the
    /// way it runs. None where it is dry.
    pub fn water_running_at(&self, q: i32, r: i32) -> Option<common::grid::Water> {
        let z = self.flat.get(&(q, r))?.top;
        self.water.get(&(q, r, z)).map(|w| *w)
    }

    /// Takes the tile at `qrz` away, and its water with it.
    pub fn remove(&self, qrz: Qrz) -> Option<EntityType> {
        let key = (qrz.q, qrz.r);
        let chunk_id = loc_to_chunk(qrz);
        let removed = self.chunks.get_mut(&chunk_id).and_then(|mut bucket| bucket.remove(&(qrz.q, qrz.r, qrz.z)))?;
        self.chunks.remove_if(&chunk_id, |_, bucket| bucket.is_empty());
        self.fine.remove(&(qrz.q, qrz.r, qrz.z));
        self.roofs.remove(&(qrz.q, qrz.r, qrz.z));
        self.water.remove(&(qrz.q, qrz.r, qrz.z));
        match self.flat.get(&key).and_then(|column| column.without(qrz.z)) {
            Some(left) => { self.flat.insert(key, left); }
            None => { self.flat.remove(&key); }
        }
        self.touch();
        Some(removed)
    }

    /// Whether the tiles of a chunk are held.
    pub fn holds(&self, chunk: ChunkId) -> bool {
        self.chunks.contains_key(&chunk)
    }

    /// Chunk eviction: every tile of the chunk goes, its column's levels before what is kept of
    /// them ([`Map::lay`]).
    pub fn remove_chunk(&self, chunk_id: ChunkId) {
        let Some(tiles) = self.chunks.get(&chunk_id).map(|bucket| bucket.keys().copied().collect::<Vec<_>>()) else { return };
        for &(q, r, _) in &tiles {
            self.flat.remove(&(q, r));
        }
        for tile in &tiles {
            self.unlie(tile);
        }
        self.chunks.remove(&chunk_id);
        self.touch();
    }

    /// The ground open to the sky in a column and what it is. Single
    /// flat-index shard probe for z, then chunk lookup for EntityType.
    pub fn get_by_qr(&self, q: i32, r: i32) -> Option<(Qrz, EntityType)> {
        let z = self.flat.get(&(q, r))?.top;
        let tile = Qrz { q, r, z };
        Some((tile, self.get(tile).unwrap_or(EntityType::Unset)))
    }

    /// The tile a body standing at `at` has to do with in that column, its
    /// level the one feet at `at` are on (`common::grid::stood`): the one
    /// it stands on, steps to or drops to, or the one that is a wall to
    /// it.
    pub fn stood(&self, at: Qrz) -> Option<Qrz> {
        let column = self.flat.get(&(at.q, at.r))?;
        let roof = |level: i32| if level == column.top && column.decks.is_empty() { None } else { self.roofed(&column, Qrz { z: level, ..at }).map(|roof| roof.z) };
        common::grid::stood(column.levels().map(|level| (level, roof(level))), at.z - 1).map(|z| Qrz { z, ..at })
    }

    /// The tiles under a column's open ground, highest first.
    pub fn under_at(&self, q: i32, r: i32) -> Vec<Floor> {
        let floor = |tile: Qrz| Some(Floor { ground: self.ground_of(tile), roof: *self.roofs.get(&(q, r, tile.z))?, water: self.water.get(&(q, r, tile.z)).map(|w| *w) });
        self.ground_under(q, r).into_iter().filter_map(floor).collect()
    }

    /// The ground under a column's open ground, highest first.
    pub fn ground_under(&self, q: i32, r: i32) -> Vec<Qrz> {
        self.flat.get(&(q, r)).map_or(Vec::new(), |column| column.under.iter().map(|&z| Qrz { q, r, z }).collect())
    }

    /// The decks over a column, highest first.
    pub fn decks(&self, q: i32, r: i32) -> Vec<Qrz> {
        self.flat.get(&(q, r)).map_or(Vec::new(), |column| column.decks.iter().map(|&z| Qrz { q, r, z }).collect())
    }

    /// Every tile of a column a body may be on, highest first: its decks
    /// among them, and not the ground those stand on.
    pub fn column(&self, q: i32, r: i32) -> Vec<Qrz> {
        self.flat.get(&(q, r)).map_or(Vec::new(), |column| column.levels().map(|z| Qrz { q, r, z }).collect())
    }

    pub fn get(&self, qrz: Qrz) -> Option<EntityType> {
        self.chunks.get(&loc_to_chunk(qrz))?.get(&(qrz.q, qrz.r, qrz.z)).copied()
    }

    /// What stands in the slots of the tile at `tile`: nothing where the
    /// map holds none there or its ground is not a decorator.
    pub fn cover_on(&self, tile: Qrz) -> common::Cover {
        match self.get(tile) {
            Some(EntityType::Decorator(d)) => d.cover,
            _ => common::Cover::NONE,
        }
    }

    /// The water over the tile at `tile`, its level and the height its
    /// surface runs through, a river's sloping between one level and the
    /// next: what the surface is drawn and floated on. None where it is
    /// dry.
    pub fn water_over(&self, tile: Qrz) -> Option<common::grid::Ground> {
        self.water.get(&(tile.q, tile.r, tile.z)).map(|w| w.surface)
    }

    /// What stands in the slots of a column's open ground
    /// ([`Map::cover_on`]): nothing where the column is not loaded.
    pub fn cover_at(&self, q: i32, r: i32) -> common::Cover {
        self.get_by_qr(q, r).map_or(common::Cover::NONE, |(tile, _)| self.cover_on(tile))
    }

    pub fn take_changed(&self) -> bool {
        self.changed.swap(false, Ordering::Relaxed)
    }

    pub fn force_changed(&self) {
        self.changed.store(true, Ordering::Relaxed);
    }

    /// Marks the map changed, for the one reader of `take_changed` and
    /// every reader of `revision`.
    fn touch(&self) {
        self.changed.store(true, Ordering::Relaxed);
        self.revision.fetch_add(1, Ordering::Relaxed);
    }

    /// A count that rises whenever a tile, its water or its surface
    /// changes: what is kept of a reading of the map is good while this
    /// stands where it stood at the reading.
    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Relaxed)
    }

    pub fn rise(&self) -> f32 { self.rise }
    pub fn radius(&self) -> f32 { self.radius }

    pub fn len(&self) -> usize {
        self.chunks.iter().map(|e| e.value().len()).sum()
    }

    pub fn heap_size_estimate(&self) -> usize {
        // Rough estimate: per entry ~48 bytes (key, what the tile is, and the map's own overhead)
        self.len() * 48
    }

    /// The tiles a walk from `qrz`: in each column beside its own, every
    /// tile a walk from its level.
    pub fn neighbors(&self, qrz: Qrz) -> Vec<(Qrz, EntityType)> {
        let mut result = Vec::new();
        for direction in qrz::DIRECTIONS.iter() {
            let n = qrz + *direction;
            for actual in self.column(n.q, n.r) {
                if common::grid::walked(actual.z, qrz.z) {
                    result.push((actual, self.get(actual).unwrap_or(EntityType::Unset)));
                }
            }
        }
        result
    }

    /// The tiles `climb` steps onto from the floor tile `qrz`
    /// ([`Climb::takes`](crate::systems::movement::Climb::takes)).
    pub fn steps(&self, qrz: Qrz, climb: crate::systems::movement::Climb) -> impl Iterator<Item = Qrz> + '_ {
        qrz::DIRECTIONS.iter().flat_map(move |d| self.column(qrz.q + d.q, qrz.r + d.r)).filter(move |&onto| climb.takes(self, qrz, onto))
    }

    pub fn greedy_path(&self, from: Qrz, toward: Qrz, max_steps: usize) -> Vec<Qrz> {
        let mut path = Vec::new();
        let mut current = from;

        for _ in 0..max_steps {
            if current.flat_distance(&toward) == 0 {
                break;
            }

            let best = self.neighbors(current)
                .into_iter()
                .min_by_key(|(n, _)| n.flat_distance(&toward));

            let Some((next, _)) = best else { break };

            if next.flat_distance(&toward) >= current.flat_distance(&toward) {
                break;
            }

            current = next;
            path.push(current);
        }

        path
    }

    /// The tile's seven vertices (six corners, then the centre) on the
    /// terrain surface, about the tile's own column: corners by the corner
    /// rule (`surface::cell_corner_zs`), the same surface the mesh draws and
    /// physics walks.
    pub fn sloped_corners(&self, qrz: Qrz) -> Vec<Vec3> {
        // About the column's foot, never the tile's world position: a mesh
        // built on these is exact however far out the tile is, and is
        // placed by its tile (`RenderOrigin::render_tile`).
        let mut verts: Vec<Vec3> = self.outline(qrz, qrz).corners.into_iter().chain([Vec2::ZERO]).map(|corner| corner.extend(0.0).xzy()).collect();
        let own = self.ground_of(qrz);
        let centre = own.above(0);
        // Beside it, the tile one standing on this one meets in each
        // column, as the walked surface reads it (`movement::surface_y_from`).
        let beside = |q: i32, r: i32| if (q, r) == (qrz.q, qrz.r) { Some(own) } else { self.stood(Qrz { q, r, z: qrz.z + 1 }).map(|tile| self.ground_of(tile)) };
        let corner_zs = crate::surface::cell_corner_zs((qrz.q, qrz.r), beside);
        for (v, z) in verts.iter_mut().zip(corner_zs) {
            v.y = crate::surface::height_y(z.unwrap_or(centre));
        }
        verts[6].y = crate::surface::height_y(centre);
        verts
    }
}

impl Map {
    /// The three tiles round a ground point and their shares of it
    /// (`qrz::Map::around`).
    pub fn around(&self, at: Vec3) -> [(Qrz, f32); 3] {
        self.geo.around(at)
    }
}

impl Convert<Qrz, Vec3> for Map {
    fn convert(&self, it: Qrz) -> Vec3 {
        self.geo.convert(it)
    }
}

impl Convert<Vec3, Qrz> for Map {
    fn convert(&self, it: Vec3) -> Qrz {
        self.geo.convert(it)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qrz::Qrz;

    fn make_flat_map() -> Map {
        let map = Map::new(qrz::Map::new(1.0, 0.8));
        for q in -5..=5 {
            for r in -5..=5 {
                map.insert(Qrz { q, r, z: 0 }, EntityType::Decorator(default()));
            }
        }
        map
    }

    /// A tile's cover is its decorator's, and a tile not loaded has none.
    #[test]
    fn cover_is_the_decorators() {
        use common::{Cover, Content};
        use crate::components::entity_type::decorator::Decorator;
        let map = make_flat_map();
        let cover = Cover::NONE.with(0, Content::Pine).with(2, Content::Brush);
        map.insert(Qrz { q: 1, r: 1, z: 0 }, EntityType::Decorator(Decorator { cover, is_solid: true }));
        assert_eq!(map.cover_at(1, 1), cover);
        assert_eq!(map.cover_at(0, 0), Cover::NONE);
        assert_eq!(map.cover_at(50, 50), Cover::NONE);
    }

    /// A deck is met by what is at its height and by nothing that asks for
    /// the ground, which stays as it was: one over it stands on the deck,
    /// one far under it on the ground, and rock over both is over the deck.
    #[test]
    fn a_deck_is_a_tile_and_no_ground() {
        let map = Map::new(qrz::Map::new(1.0, 0.8));
        let bare = EntityType::Decorator(default());
        let (q, r) = (3, -2);
        let at = |z: i32| Qrz { q, r, z };
        map.insert(at(-12), bare);
        map.deck(at(9), 40, bare);
        assert_eq!((map.column(q, r), map.get_by_qr(q, r).map(|(tile, _)| tile)), (vec![at(9), at(-12)], Some(at(-12))));
        assert!(map.decked(at(9)) && !map.decked(at(-12)) && !map.open(at(9)) && map.open(at(-12)));
        assert_eq!((map.ground_at(q, r).map(|ground| ground.z), map.under_at(q, r), map.highest_roof(q, r)), (Some(-12), vec![], None));
        assert_eq!(map.ground_of(at(9)).fine, 40);
        for (feet, meets) in [(30, 9), (9, 9), (7, 9), (6, -12), (0, -12)] {
            assert_eq!(map.stood(at(feet + 1)), Some(at(meets)), "feet at {feet}");
        }
        assert_eq!(map.stood(at(9)), Some(at(9)), "feet at the deck's own thickness meet its side");
        assert_eq!((map.roof_over(at(-12)).map(|roof| roof.z), map.roof_over(at(9))), (Some(8), None));
        assert!(!map.under_rock(at(-12)) && !map.under_rock(at(9)));

        // Into the mouth of a cave, a cliff over it and its floor under it
        map.insert(at(30), bare);
        map.insert_under(q, r, Floor { ground: (-12).into(), roof: 20.into(), water: None }, bare);
        assert_eq!(map.column(q, r), vec![at(30), at(9), at(-12)]);
        assert_eq!((map.roof_over(at(9)).map(|roof| roof.z), map.under_at(q, r).len()), (Some(20), 1));
        assert!(map.under_rock(at(9)) && map.open(at(30)));
        assert_eq!(map.highest_roof(q, r).map(|roof| roof.z), Some(20));

        // What lies on it changes it alone
        let laden = EntityType::Decorator(crate::components::entity_type::decorator::Decorator { cover: common::Cover::NONE.with_boulder(2), is_solid: true });
        map.insert(at(9), laden);
        assert_eq!((map.get(at(9)), map.get(at(-12)), map.column(q, r).len()), (Some(laden), Some(bare), 3));
        map.remove_chunk(loc_to_chunk(at(9)));
        assert_eq!((map.column(q, r), map.get(at(9))), (vec![], None));
    }

    /// Ground nearer under a deck than anything goes is what the deck stands
    /// on: no body is on it, and it is the column's ground all the same.
    #[test]
    fn a_deck_stands_on_ground_close_under_it() {
        let map = Map::new(qrz::Map::new(1.0, 0.8));
        let bare = EntityType::Decorator(default());
        for (q, deep) in [(0, common::grid::HEADROOM), (1, common::grid::HEADROOM + 1)] {
            map.insert(Qrz { q, r: 0, z: 0 }, bare);
            map.deck(Qrz { q, r: 0, z: deep }, 0, bare);
        }
        assert_eq!((map.column(0, 0).len(), map.column(1, 0).len()), (1, 2));
        assert_eq!(map.stood(Qrz { q: 0, r: 0, z: 1 }), Some(Qrz { q: 0, r: 0, z: common::grid::HEADROOM }), "a wall to one beside it");
        assert_eq!(map.ground_at(0, 0).map(|ground| ground.z), Some(0));
    }

    /// A path steps a tile nearer the goal each step, on the flat and up a
    /// slope of one level a tile.
    #[test]
    fn greedy_path_steps_toward_the_goal_on_the_flat_and_up_a_slope() {
        let flat = make_flat_map();
        let path = flat.greedy_path(Qrz { q: 0, r: 0, z: 0 }, Qrz { q: 3, r: 0, z: 0 }, 10);
        assert_eq!(path.len(), 3);
        assert_eq!(path.last().unwrap().flat_distance(&Qrz { q: 3, r: 0, z: 0 }), 0);

        let slope = Map::new(qrz::Map::new(1.0, 0.8));
        for q in 0..=4 {
            slope.insert(Qrz { q, r: 0, z: q }, EntityType::Decorator(default()));
        }
        let path = slope.greedy_path(Qrz { q: 0, r: 0, z: 0 }, Qrz { q: 4, r: 0, z: 4 }, 10);
        assert_eq!(path.len(), 4);
        assert_eq!(*path.last().unwrap(), Qrz { q: 4, r: 0, z: 4 });
    }

    #[test]
    fn greedy_path_stops_at_cliff() {
        let map = Map::new(qrz::Map::new(1.0, 0.8));
        map.insert(Qrz { q: 0, r: 0, z: 0 }, EntityType::Decorator(default()));
        map.insert(Qrz { q: 1, r: 0, z: 0 }, EntityType::Decorator(default()));
        map.insert(Qrz { q: 2, r: 0, z: 5 }, EntityType::Decorator(default()));

        let path = map.greedy_path(
            Qrz { q: 0, r: 0, z: 0 },
            Qrz { q: 3, r: 0, z: 0 },
            10,
        );
        assert_eq!(path.len(), 1);
        assert_eq!(path[0], Qrz { q: 1, r: 0, z: 0 });
    }

    /// A column holds a tile under another: each is found from its own
    /// height, the upper from the sky, and a walk is to the tile at the
    /// walker's level, not the one over it.
    #[test]
    fn a_column_holds_a_tile_under_another() {
        let map = make_flat_map();
        let (roof, cave) = (Qrz { q: 1, r: 0, z: 20 }, Qrz { q: 1, r: 0, z: 0 });
        map.insert(roof, EntityType::Decorator(default()));
        map.insert_under(cave.q, cave.r, Floor { ground: common::grid::Ground::level(cave.z), roof: common::grid::HEADROOM.into(), water: None }, EntityType::Decorator(default()));
        assert_eq!(map.get_by_qr(1, 0).map(|(tile, _)| tile), Some(roof));
        assert!(map.open(roof) && !map.open(cave));
        assert_eq!((map.roof_over(roof), map.roof_over(cave)), (None, Some(common::grid::HEADROOM.into())));
        assert_eq!((map.highest_roof(1, 0), map.highest_roof(0, 0)), (map.roof_over(cave), None));
        // Feet on the cave's floor, on the roof, and in the rock between.
        assert_eq!(map.stood(Qrz { q: 1, r: 0, z: 1 }), Some(cave));
        assert_eq!(map.stood(Qrz { q: 1, r: 0, z: 21 }), Some(roof));
        assert_eq!(map.stood(Qrz { q: 1, r: 0, z: 12 }), Some(roof));
        assert!(map.get(roof).is_some() && map.get(cave).is_some());
        let beside: Vec<Qrz> = map.neighbors(Qrz { q: 0, r: 0, z: 0 }).into_iter().map(|(tile, _)| tile).collect();
        assert!(beside.contains(&cave) && !beside.contains(&roof));
        map.remove(roof);
        assert_eq!(map.get_by_qr(1, 0).map(|(tile, _)| tile), Some(cave));
    }

    /// Whoever reads the map on another thread as a chunk comes finds each column of it whole or
    /// not there: with its ground come what is hollow under that, how it lies, its water and its
    /// corners. A mesh is built from such a reading once.
    #[test]
    fn a_column_comes_whole() {
        let map = Map::new(qrz::Map::new(1.0, 0.8));
        let kind = EntityType::Decorator(default());
        let sky = (common::grid::Ground { z: 40, fine: 3 }, kind, Some(common::grid::Water::from(43)));
        let floors = [
            Floor { ground: common::grid::Ground { z: 20, fine: -2 }, roof: 30.into(), water: None },
            Floor { ground: 0.into(), roof: 12.into(), water: Some(2.into()) },
        ];
        let mut bent = Bends::default();
        bent.0[2] = common::corner::Bend::slid(1, 2);
        let chunks: Vec<ChunkId> = (0..60).map(|m| ChunkId(m, 0)).collect();
        std::thread::scope(|scope| {
            for reader in 0..3 {
                let (map, chunks) = (map.clone(), &chunks);
                scope.spawn(move || for (q, r) in chunks.iter().skip(reader).flat_map(|&chunk| crate::chunk::chunk_tiles(chunk)) {
                    let ground = loop {
                        if let Some(ground) = map.ground_at(q, r) {
                            break ground;
                        }
                        std::hint::spin_loop();
                    };
                    let read = (ground, map.under_at(q, r), map.water_running_at(q, r), map.bends_at(q, r));
                    assert_eq!(read, (sky.0, floors.to_vec(), sky.2, bent), "the column ({q}, {r}) came in parts");
                });
            }
            for &chunk in &chunks {
                let count = crate::chunk::chunk_tiles(chunk).count();
                let under: Vec<Under> = (0..count as u16).flat_map(|column| floors.map(|floor| (column, floor, kind))).collect();
                let bends: Vec<(u16, Bends)> = (0..count as u16).map(|column| (column, bent)).collect();
                map.lay(chunk, &vec![sky; count], &under, &bends, &[]);
            }
        });
    }

    /// Water lies over one tile of a column: a cave is flooded under dry
    /// ground, and dry under a pool, and a tile's water goes with it.
    #[test]
    fn water_lies_over_one_tile_of_its_column() {
        let map = make_flat_map();
        let (roof, cave) = (Qrz { q: 1, r: 0, z: 20 }, Qrz { q: 1, r: 0, z: 0 });
        let floor = Floor { ground: common::grid::Ground::level(0), roof: 17.into(), water: Some(3.into()) };
        map.insert(roof, EntityType::Decorator(default()));
        map.insert_under(1, 0, floor, EntityType::Decorator(default()));
        assert_eq!((map.water_over(cave).map(|w| w.z), map.water_over(roof), map.water_at(1, 0)), (Some(3), None, None));
        assert_eq!(map.under_at(1, 0), vec![floor]);
        map.set_water(cave, None::<i32>);
        map.set_water(roof, Some(22));
        assert_eq!((map.water_over(cave), map.water_at(1, 0)), (None, Some(22)));
        map.remove(roof);
        assert_eq!(map.water_at(1, 0), None, "the pool stayed when its bed went");
    }

    #[test]
    fn greedy_path_max_steps_limits() {
        let map = make_flat_map();
        let path = map.greedy_path(
            Qrz { q: 0, r: 0, z: 0 },
            Qrz { q: 5, r: 0, z: 0 },
            2,
        );
        assert_eq!(path.len(), 2);
    }

    #[test]
    fn greedy_path_no_progress_stops() {
        let map = Map::new(qrz::Map::new(1.0, 0.8));
        map.insert(Qrz { q: 0, r: 0, z: 0 }, EntityType::Decorator(default()));

        let path = map.greedy_path(
            Qrz { q: 0, r: 0, z: 0 },
            Qrz { q: 5, r: 0, z: 0 },
            10,
        );
        assert!(path.is_empty());
    }
}
