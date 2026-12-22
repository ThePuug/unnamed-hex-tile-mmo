//! Gathering: a player works at what it gathers for a time, and the yield
//! then lies at once as a pile, kept for it until it lets go. What lies
//! on the ground lies one stack or one piece to a slot; a loot window
//! opens on a tile and shows its piles, a slot to a cell, to every player who has one
//! open there, and each takes what it may into its bag. Every tile
//! changed keeps the change, and every client holding the tile learns it.
//! Every stack or piece that appears or changes holder is announced as
//! a [`Moved`].

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use bevy::{ecs::system::SystemParam, prelude::*};
use common::summary::{SummarySource, TileSample};
use common_bevy::{
    chunk::{loc_to_chunk, ChunkId},
    components::{
        entity_type::{decorator::Decorator, EntityType},
        equipment::{Equipment, Inventory, Lot},
        heading::Heading,
        position::Position,
        Loc,
    },
    message::{Do, Event, Outcome, Try},
    moment::Moment,
    resources::map::Map,
    systems::movement::{stand_point, stepped},
};
use qrz::Qrz;

use crate::systems::{
    actor::VisibleChunkCache,
    characters::Character,
    economy::{Cause, Holder, Moved},
};

/// Every tile players have changed, as its cover now stands. A tile is its
/// generated cover with its change laid over: whatever builds a tile for
/// the map or the wire takes it through [`WorldChanges::laid_over`], and a
/// summary reads its samples through [`WorldChanges::over`]. A tile is a
/// point, so a change under rock is that tile's and never the ground's
/// over it; a summary reads the open ground's alone.
///
/// Where changes outlive the server, a chunk's arrive when it is recalled:
/// a chunk is built only once [`WorldChanges::holds`] it, and a summary
/// [`WorldChanges::seek`]s the changes under it, which arrive fresh.
#[derive(Resource, Default)]
pub struct WorldChanges {
    /// Shared with the summary tasks in flight, each reading the changes
    /// as they stood when it set out; a change copies it while one holds it.
    tiles: Arc<Columns>,
    /// Changes made to open ground since the summaries were last revised.
    fresh: Vec<Change>,
    /// The chunks whose kept changes are laid here, where changes are kept;
    /// none where every change was made in this run, and every chunk's are.
    recalled: Option<HashSet<ChunkId>>,
    /// Chunks asked after and not yet recalled.
    wanted: HashSet<ChunkId>,
    /// Chunks first asked after since the wanted were last taken.
    newly_wanted: Vec<ChunkId>,
    /// Boxes of tiles asked after, as `(q, r)` corners, not yet read.
    sought: Vec<((i32, i32), (i32, i32))>,
}

/// A tile players changed: its cover before the change and after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Change {
    pub tile: Qrz,
    pub before: common::Cover,
    pub after: common::Cover,
}

/// A changed tile of a column: its level, whether it is the column's
/// ground open to the sky, and its cover.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Laid {
    z: i32,
    open: bool,
    cover: common::Cover,
}

/// The changed tiles, by their column.
type Columns = HashMap<(i32, i32), Vec<Laid>>;

/// The cover laid on a column's open ground, where that was changed.
fn open(tiles: &Columns, q: i32, r: i32) -> Option<common::Cover> {
    tiles.get(&(q, r))?.iter().find(|laid| laid.open).map(|laid| laid.cover)
}

impl WorldChanges {
    /// The tile `typ` at `qrz` as players have left it.
    pub fn laid_over(&self, qrz: Qrz, typ: EntityType) -> EntityType {
        match (typ, self.get(qrz)) {
            (EntityType::Decorator(d), Some(cover)) => EntityType::Decorator(Decorator { cover, ..d }),
            _ => typ,
        }
    }

    /// `source` with every change laid over its tiles, as the changes
    /// stand now.
    pub fn over<S: SummarySource>(&self, source: S) -> LaidOver<S> {
        LaidOver { source, tiles: self.tiles.clone() }
    }

    /// The changes made since the last call, in the order they were made.
    pub fn take_fresh(&mut self) -> Vec<Change> {
        std::mem::take(&mut self.fresh)
    }

    /// The cover players left on the tile at `tile`, where they changed
    /// it.
    pub fn get(&self, tile: Qrz) -> Option<common::Cover> {
        self.tiles.get(&(tile.q, tile.r))?.iter().find(|laid| laid.z == tile.z).map(|laid| laid.cover)
    }

    /// Whether the changed tile at `tile` is its column's ground open to
    /// the sky.
    pub fn open(&self, tile: Qrz) -> bool {
        self.tiles.get(&(tile.q, tile.r)).is_some_and(|column| column.iter().any(|laid| laid.z == tile.z && laid.open))
    }

    /// How many tiles players changed are laid here.
    pub fn len(&self) -> usize {
        self.tiles.values().map(Vec::len).sum()
    }

    /// Whether every change kept on `chunk` is laid here. One that is not
    /// is asked after, and held once recalled.
    pub fn holds(&mut self, chunk: ChunkId) -> bool {
        let held = self.recalled.as_ref().is_none_or(|recalled| recalled.contains(&chunk));
        if !held && self.wanted.insert(chunk) {
            self.newly_wanted.push(chunk);
        }
        held
    }

    /// Asks after every change kept on a tile with `min.0 <= q <= max.0`
    /// and `min.1 <= r <= max.1`, where changes are kept. Each arrives as a
    /// fresh change, but on a chunk held here, whose changes are newer.
    pub fn seek(&mut self, min: (i32, i32), max: (i32, i32)) {
        if self.recalled.is_some() {
            self.sought.push((min, max));
        }
    }

    /// From now on a chunk's changes are here only once recalled: changes
    /// outlive the server. Changes already made stay.
    pub fn keep(&mut self) {
        self.recalled.get_or_insert_default();
    }

    /// The chunks first asked after since the last call. Each is asked
    /// after once, however often [`WorldChanges::holds`] is asked of it.
    pub fn take_wanted(&mut self) -> Vec<ChunkId> {
        std::mem::take(&mut self.newly_wanted)
    }

    /// The boxes of tiles asked after since the last call.
    pub fn take_sought(&mut self) -> Vec<((i32, i32), (i32, i32))> {
        std::mem::take(&mut self.sought)
    }

    /// Lays each kept cover in `kept` over its tile, as a change from the
    /// tile as it stands here, what `generated` gives where it is
    /// unchanged: its cover as the world made it and whether it is its
    /// column's open ground, none where the column has no tile there, on
    /// which nothing is laid. None on a chunk held here either, whose
    /// changes are newer than any kept.
    pub fn recall(&mut self, kept: impl IntoIterator<Item = (Qrz, common::Cover)>, generated: impl Fn(Qrz) -> Option<(common::Cover, bool)>) {
        for (tile, cover) in kept {
            let held = self.recalled.as_ref().is_some_and(|recalled| recalled.contains(&loc_to_chunk(tile)));
            let Some((made, open)) = generated(tile) else { continue };
            let before = self.get(tile).unwrap_or(made);
            if !held && before != cover {
                self.set(tile, open, before, cover);
            }
        }
    }

    /// Notes every change kept on `chunk` as laid here.
    pub fn recalled(&mut self, chunk: ChunkId) {
        self.wanted.remove(&chunk);
        self.recalled.get_or_insert_default().insert(chunk);
    }

    /// Every tree felled and every boulder mined within `radius` tiles of
    /// `(q, r)`, by the rule a gather follows, with nothing left lying: a
    /// clearing laid down before the world is served, so what the far
    /// ground makes of a change can be seen without making it by hand.
    /// Where it `fades`, each one falls by a chance that runs from certain
    /// at the centre to none at the radius, drawn from where it stands, so
    /// the clearing thins out into the wood the same way every time. Every
    /// tile it clears is a fresh change, which the summaries take in before
    /// the first client is sent one. `ground_at` gives a column's open
    /// ground, its level and its cover.
    pub fn clearing(ground_at: impl Fn(i32, i32) -> (i32, common::Cover), (q, r): (i32, i32), radius: i32, fades: bool) -> Self {
        let mut changes = Self::default();
        for dq in -radius..=radius {
            for dr in (-radius).max(-dq - radius)..=radius.min(-dq + radius) {
                let (z, generated) = ground_at(q + dq, r + dr);
                let distance = Qrz { q: q + dq, r: r + dr, z: 0 }.flat_distance(&Qrz { q, r, z: 0 });
                let chance = if fades { 1.0 - distance as f64 / (radius + 1) as f64 } else { 1.0 };
                let cleared = (0..common::TILE_SLOTS as usize)
                    .filter(|&k| generated.content(k) != common::Content::Spanned && roll(q + dq, r + dr, k) < chance)
                    .fold(generated, |cover, k| common::gathering::harvest(cover, k).map_or(cover, |h| h.cover));
                if cleared != generated {
                    changes.set(Qrz { q: q + dq, r: r + dr, z }, true, generated, cleared);
                }
            }
        }
        changes
    }

    /// Lays `after` over the tile at `tile`, which stood as `before`:
    /// `open` where it is its column's ground open to the sky, whose
    /// changes the summaries take.
    fn set(&mut self, tile: Qrz, open: bool, before: common::Cover, after: common::Cover) {
        let column = Arc::make_mut(&mut self.tiles).entry((tile.q, tile.r)).or_default();
        column.retain(|laid| laid.z != tile.z);
        column.push(Laid { z: tile.z, open, cover: after });
        if open {
            self.fresh.push(Change { tile, before, after });
        }
    }
}

/// A number in `[0, 1)` fixed by slot `k` of column `(q, r)`: a splitmix of
/// the three.
pub(crate) fn roll(q: i32, r: i32, k: usize) -> f64 {
    let mut x = (q as u32 as u64) << 32 | r as u32 as u64;
    x = x.wrapping_add((k as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    (x >> 11) as f64 / (1u64 << 53) as f64
}

/// A summary source with the players' changes laid over its tiles.
pub struct LaidOver<S> {
    source: S,
    tiles: Arc<Columns>,
}

impl<S: SummarySource> SummarySource for LaidOver<S> {
    fn sample(&self, q: i32, r: i32) -> Option<TileSample> {
        let mut sample = self.source.sample(q, r)?;
        if let Some(cover) = open(&self.tiles, q, r) {
            sample.cover = cover;
        }
        Some(sample)
    }

    fn cover(&self, w: i64, q: i32, r: i32) -> Option<common::Cover> {
        open(&self.tiles, q, r).or_else(|| self.source.cover(w, q, r))
    }

    fn cell(&self, r: u32, sq: i32, sr: i32) -> Option<(common::grid::Ground, u16)> {
        self.source.cell(r, sq, sr)
    }
}

/// A pile: the stack or the piece lying in one slot of a tile, and the
/// player it is kept for, who gathered it and has not yet let go of it.
#[derive(Clone, Copy, Debug)]
struct Pile {
    lot: Lot,
    kept_for: Option<Entity>,
}

/// Everything lying on the ground: one stack or one piece to a slot of a
/// tile, each a pile of its own. A pile's content in the cover says where it lies and
/// what it looks like; this says what is in it.
#[derive(Resource, Default)]
pub struct Piles(HashMap<PileKey, Pile>);

/// A pile's place: its tile and its slot there.
pub type PileKey = (Qrz, usize);

/// What a loot window shows: a tile's slots, each the pile its player may
/// take from, in slot order.
pub type Cells = [Option<Lot>; common::TILE_SLOTS as usize];

impl Piles {
    /// What the pile at `key` holds, where one lies.
    pub fn held(&self, key: PileKey) -> Option<Lot> {
        self.0.get(&key).map(|pile| pile.lot)
    }

    /// Lays `lot` at `key` as a pile that is anyone's, on the cover's
    /// pile there.
    pub fn lay(&mut self, key: PileKey, lot: impl Into<Lot>) {
        self.0.insert(key, Pile { lot: lot.into(), kept_for: None });
    }

    /// Lays a kept pile holding `lot` at `key`, anyone's, where none
    /// lies already.
    pub fn recall(&mut self, key: PileKey, lot: Lot) {
        self.0.entry(key).or_insert(Pile { lot, kept_for: None });
    }

    /// What `ent` may take at `key`, or anyone may where it is none: the
    /// pile there, unless it is kept for another player who has not let
    /// go of it.
    fn open_to(&self, key: PileKey, ent: Option<Entity>, windows: &Windows) -> Option<Lot> {
        let pile = self.0.get(&key)?;
        let kept = pile.kept_for.is_some_and(|other| Some(other) != ent && windows.keeps(other, key.0));
        (!kept).then_some(pile.lot)
    }

    /// What `ent`'s window on the tile at `tile` shows.
    fn cells(&self, tile: Qrz, ent: Entity, windows: &Windows) -> Cells {
        std::array::from_fn(|slot| self.open_to((tile, slot), Some(ent), windows))
    }
}

/// Players changed the tile at `tile`: what stands on it, or what a pile
/// on it holds.
#[derive(Message, Clone, Copy, Debug)]
pub struct TileChanged {
    pub tile: Qrz,
}

/// The tile a player has its loot window open on. The window shows the
/// tile's piles, to any number of players at once, and closes the moment
/// its player leaves its [`Stance`].
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Looting {
    pub tile: Qrz,
}

/// Where a player stood and faced as it last began a work or opened its
/// loot window, which moving from there or turning from that facing
/// breaks off. While it settles (`activation::SETTLE`) the stance follows
/// it instead: the walk under way at the press is still arriving then.
#[derive(Component, Clone, Copy, Debug)]
pub struct Stance {
    at: Position,
    facing: Heading,
    began: Moment,
}

impl Stance {
    pub fn new(at: Position, facing: Heading, began: Moment) -> Self {
        Self { at, facing, began }
    }

    /// Whether a player at `position` facing `heading` at `now` has kept
    /// it.
    pub fn kept(&mut self, position: Position, heading: Heading, now: Moment) -> bool {
        if now.since(self.began) < common_bevy::components::activation::SETTLE {
            (self.at, self.facing) = (position, heading);
        }
        self.at == position && self.facing == heading
    }
}

/// Every open loot window, and who is in the world to have one.
#[derive(SystemParam)]
pub struct Windows<'w, 's> {
    open: Query<'w, 's, (Entity, &'static Looting, Has<Working>)>,
    actors: Query<'w, 's, (), With<Loc>>,
}

impl Windows<'_, '_> {
    /// The tile `ent`'s window is open on.
    fn of(&self, ent: Entity) -> Option<Qrz> {
        self.open.get(ent).ok().map(|(_, looting, _)| looting.tile)
    }

    /// Whether `ent` still keeps what it gathered on `tile`: it is in the
    /// world and has no window open elsewhere. Closing its window lets go
    /// of it outright ([`release`]).
    fn keeps(&self, ent: Entity, tile: Qrz) -> bool {
        self.actors.contains(ent) && self.of(ent).is_none_or(|open| open == tile)
    }

    /// Every player with a window open on `tile`, and whether it is at
    /// work.
    fn on(&self, tile: Qrz) -> impl Iterator<Item = (Entity, bool)> + '_ {
        self.open.iter().filter(move |(_, looting, _)| looting.tile == tile).map(|(ent, _, working)| (ent, working))
    }
}

/// Whether column `(q, r)` lies in the reach of a player on `here` facing
/// `heading`: its own or one of the three in its front half.
pub(crate) fn in_reach(here: Qrz, heading: Heading, q: i32, r: i32) -> bool {
    (q, r) == (here.q, here.r) || heading.front_dirs().iter().any(|&d| (q, r) == (here.q + d.q, here.r + d.r))
}

/// The ground as players change it: each change goes to the map, to the
/// changes every later tile is built with, and to every player holding the
/// tile's chunk. A change a player makes is announced as [`TileChanged`];
/// one the world lays, as a den's clearing, is not.
#[derive(SystemParam)]
pub struct Ground<'w, 's> {
    map: Res<'w, Map>,
    changes: ResMut<'w, WorldChanges>,
    holders: Query<'w, 's, (Entity, &'static VisibleChunkCache)>,
    changed: MessageWriter<'w, TileChanged>,
}

impl Ground<'_, '_> {
    /// What stands in the slots of the tile at `tile`, where the map
    /// holds it.
    pub fn on(&self, tile: Qrz) -> Option<common::Cover> {
        match self.map.get(tile)? {
            EntityType::Decorator(decorator) => Some(decorator.cover),
            _ => None,
        }
    }

    /// The open ground of column `(q, r)`, where the map holds it: what
    /// a hub, a den and everything built stand on.
    pub fn open(&self, q: i32, r: i32) -> Option<Qrz> {
        self.map.get_by_qr(q, r).map(|(tile, _)| tile)
    }

    /// What stands in the slots of column `(q, r)`'s open ground, where
    /// the map holds it.
    pub fn cover(&self, q: i32, r: i32) -> Option<common::Cover> {
        self.lies(q, r).map(|(_, cover)| cover)
    }

    /// The height of column `(q, r)`'s open ground and what stands in its
    /// slots, where the map holds it.
    pub fn lies(&self, q: i32, r: i32) -> Option<(i32, common::Cover)> {
        let tile = self.open(q, r)?;
        Some((tile.z, self.on(tile)?))
    }

    /// A player's change to the open ground of column `(q, r)`, which the
    /// map holds.
    pub fn set(&mut self, writer: &mut MessageWriter<Do>, q: i32, r: i32, cover: common::Cover) {
        if let Some(tile) = self.open(q, r) {
            self.set_on(writer, tile, cover);
        }
    }

    /// A player's change to the tile at `tile`, which the map holds.
    pub fn set_on(&mut self, writer: &mut MessageWriter<Do>, tile: Qrz, cover: common::Cover) {
        self.put_on(writer, tile, cover);
        self.changed.write(TileChanged { tile });
    }

    /// A change to what a pile on the tile at `tile` holds, which left
    /// the tile's cover as it was.
    fn piled(&mut self, tile: Qrz) {
        self.changed.write(TileChanged { tile });
    }

    /// The map the ground is read from.
    pub fn map(&self) -> &Map {
        &self.map
    }

    /// Lays `cover` over the open ground of column `(q, r)`, where the
    /// map holds it, for every client holding its chunk.
    pub fn put(&mut self, writer: &mut MessageWriter<Do>, q: i32, r: i32, cover: common::Cover) {
        if let Some(tile) = self.open(q, r) {
            self.put_on(writer, tile, cover);
        }
    }

    /// Lays `cover` over the tile at `tile`, where the map holds it, for
    /// every client holding its chunk.
    pub fn put_on(&mut self, writer: &mut MessageWriter<Do>, tile: Qrz, cover: common::Cover) {
        let Some(EntityType::Decorator(decorator)) = self.map.get(tile) else { return };
        let open = self.map.open(tile);
        self.map.insert(tile, EntityType::Decorator(Decorator { cover, ..decorator }));
        self.changes.set(tile, open, decorator.cover, cover);
        let chunk = loc_to_chunk(tile);
        for (holder, cache) in &self.holders {
            if cache.sent.contains(&chunk) {
                writer.write(Do { event: Event::CoverChanged { ent: holder, tile, cover } });
            }
        }
    }
}

/// The work a player is at: gathering slot `slot` of the tile at `tile`,
/// done at `until`. Leaving its [`Stance`] or being struck breaks it off.
#[derive(Component, Clone, Copy, Debug)]
pub struct Working {
    pub tile: Qrz,
    pub slot: usize,
    pub until: Moment,
}

/// Tells everyone who sees `ent` what it is doing at a gather.
fn show(ent: Entity, activity: Option<common::gathering::Activity>, commands: &mut Commands) {
    commands.write_message(Do { event: Event::Activity { ent, activity } });
}

/// Stops `ent`'s work: it is seen stooped to its pile where its loot
/// window is open, doing nothing otherwise.
fn stop(ent: Entity, looting: bool, commands: &mut Commands) {
    commands.entity(ent).remove::<Working>();
    show(ent, looting.then_some(common::gathering::Activity::Pickup), commands);
}

/// What players do to the piles and each other's windows on them.
#[derive(SystemParam)]
pub struct Looters<'w, 's> {
    commands: Commands<'w, 's>,
    writer: MessageWriter<'w, Do>,
    piles: ResMut<'w, Piles>,
    ground: Ground<'w, 's>,
    windows: Windows<'w, 's>,
    moved: MessageWriter<'w, Moved>,
}

impl Looters<'_, '_> {
    /// Opens `ent`'s loot window on `tile`, held by the stance the player
    /// has. A window it had open elsewhere closes, and what it kept there
    /// is let go.
    fn open(&mut self, ent: Entity, tile: Qrz) {
        if let Some(was) = self.windows.of(ent).filter(|&was| was != tile) {
            self.release(ent, was);
        }
        let cells = self.piles.cells(tile, ent, &self.windows);
        self.commands.entity(ent).insert(Looting { tile });
        self.writer.write(Do { event: Event::Loot { ent, cells: Some(cells) } });
    }

    /// Closes `ent`'s window, which shows it nothing more.
    fn close(&mut self, ent: Entity, working: bool) {
        self.commands.entity(ent).remove::<Looting>();
        self.writer.write(Do { event: Event::Loot { ent, cells: None } });
        if !working {
            show(ent, None, &mut self.commands);
        }
    }

    /// Tells each player with a window on `tile`, but `skip`, what it now
    /// shows, and closes one it shows nothing.
    fn refresh(&mut self, tile: Qrz, skip: Option<Entity>) {
        let open: Vec<(Entity, bool)> = self.windows.on(tile).filter(|(ent, _)| Some(*ent) != skip).collect();
        for (ent, working) in open {
            let cells = self.piles.cells(tile, ent, &self.windows);
            if cells.iter().all(Option::is_none) {
                self.close(ent, working);
            } else {
                self.writer.write(Do { event: Event::Loot { ent, cells: Some(cells) } });
            }
        }
    }

    /// Lets go of every pile on `tile` kept for `ent`: each is anyone's,
    /// and joins the tile's pile of its kind where one lies. Everyone
    /// else with a window there sees them.
    fn release(&mut self, ent: Entity, tile: Qrz) {
        let Some(before) = self.ground.on(tile) else { return };
        let mut cover = before;
        for slot in 0..common::TILE_SLOTS as usize {
            let Some(pile) = self.piles.0.get_mut(&(tile, slot)).filter(|pile| pile.kept_for == Some(ent)) else { continue };
            pile.kept_for = None;
            let Lot::Stack(stack) = pile.lot else { continue };
            let joins = (0..common::TILE_SLOTS as usize).find(|&other| {
                other != slot && self.piles.0.get(&(tile, other)).is_some_and(|pile| pile.lot.joins(stack.into()) && pile.kept_for.is_none())
            });
            let Some(other) = joins else { continue };
        if air.state == common_bevy::components::Air::Gliding {
            info!("gather: {ent} asked gliding");
            continue;
        }
            if let Some(pile) = self.piles.0.get_mut(&(tile, other)) {
                pile.lot.grow(stack.count);
                self.piles.0.remove(&(tile, slot));
                cover = common::gathering::emptied(cover, slot);
                self.moved.write(Moved::stack(stack, Holder::Pile(tile, slot), Holder::Pile(tile, other), Cause::LetGo));
            }
        }
        if cover != before {
            self.ground.set_on(&mut self.writer, tile, cover);
        }
        self.refresh(tile, Some(ent));
    }

    /// Lays `lot` down by one standing at `at`, at `from`, xz from the
    /// centre of tile `frame`, on the tile it stands on: a stack onto a
    /// pile of its kind there that `taker` may take from, or anyone may
    /// where there is none, or else, as a piece always does, as a new
    /// pile in the tile's free slot nearest; a tile with neither spills
    /// it the same way onto the tiles round it that it meets within a
    /// step of its height. Every window open where it lands shows it.
    /// None where the map does not hold the tile or none of those takes
    /// it, and nothing is laid.
    pub(crate) fn lay(&mut self, lot: impl Into<Lot>, at: Qrz, frame: (i32, i32), from: Vec2, taker: Option<Entity>) -> Option<PileKey> {
        let lot = lot.into();
        let here = self.ground.map.stood(at)?;
        let cover = self.ground.on(here)?;
        let round: Vec<(Qrz, common::Cover)> = AROUND
            .iter()
            .filter_map(|&(dq, dr)| {
                let tile = self.ground.map.stood(Qrz { q: at.q + dq, r: at.r + dr, z: at.z })?;
                (common::grid::walked(tile.z, here.z, 1)).then_some((tile, self.ground.on(tile)?))
            })
            .collect();
        let joins = |key| self.piles.open_to(key, taker, &self.windows).is_some_and(|lying| lying.joins(lot));
        let (tile, cover, slot, onto) = landing(&[(here, cover)], joins, frame, from).or_else(|| landing(&round, joins, frame, from))?;
        if onto {
            if let (Some(pile), Lot::Stack(stack)) = (self.piles.0.get_mut(&(tile, slot)), lot) {
                pile.lot.grow(stack.count);
            }
            self.ground.piled(tile);
        } else {
            self.piles.0.insert((tile, slot), Pile { lot, kept_for: None });
            self.ground.set_on(&mut self.writer, tile, lot.left(cover, slot));
        }
        self.refresh(tile, None);
        Some((tile, slot))
    }

    /// Announces that `lot` went from one holder to another.
    pub(crate) fn moved(&mut self, lot: impl Into<Lot>, from: Holder, to: Holder, cause: Cause) {
        self.moved.write(Moved::lot(lot.into(), from, to, cause));
    }
}

/// Answers each gather a player asks for: the slot must lie in its reach,
/// and the player be on its feet, not swimming and not gliding.
/// A pile there opens the player's window on its tile at once, where the
/// tile holds something it may take. Something gatherable there sets the
/// player to work on it, unless it is at work already.
pub fn try_gather(
    mut reader: MessageReader<Try>,
    mut looters: Looters,
    time: Res<Time>,
    nntree: Res<common_bevy::plugins::nntree::NNTree>,
    mut players: Query<(&Loc, &mut Heading, &mut common_bevy::components::Turn, &mut Position, Has<Working>, Option<&EntityType>, Option<&common_bevy::components::status::Status>, &common_bevy::components::AirTime)>,
) {
    let now = Moment::ZERO + time.elapsed();
    for message in reader.read() {
        let Try { event: Event::Gather { ent, q, r, slot } } = message else { continue };
        let (ent, q, r, slot) = (*ent, *q, *r, *slot as usize);
        let Ok((loc, heading, _, position, working, typ, status, air)) = players.get(ent) else {
            warn!("gather: {ent} is not a player");
            continue;
        };
        let draft = common_bevy::components::entity_type::actor::ActorIdentity::draft_of(typ, status);
        if common_bevy::systems::movement::swimming(*position, draft, &looters.ground.map) {
            info!("gather: {ent} asked swimming");
            continue;
        }
        let (loc, heading, position) = (**loc, *heading, *position);
        if !in_reach(loc, heading, q, r) || slot >= common::TILE_SLOTS as usize {
            info!("gather: {ent} at {loc:?} asked out of reach for slot {slot} of ({q}, {r})");
            continue;
        }
        let Some((tile, cover)) = looters.ground.map.stood(Qrz { q, r, z: loc.z }).and_then(|tile| Some((tile, looters.ground.on(tile)?))) else {
            info!("gather: {ent} asked for ({q}, {r}), which the map does not hold");
            continue;
        };
        // A construct is used, which `building::try_use` answers
        if common::building::used(cover, slot) {
            continue;
        }
        // Answered, the player turns to face what it gathers and steps to
        // where the work reaches it, where the way there is open.
        let (x, z) = common_bevy::geometry::slot_point(cover, (q, r), slot, (position.tile.q, position.tile.r));
        let facing = Heading::facing(position.offset.xz(), Vec2::new(x, z)).unwrap_or(heading);
        let activity = if cover.content(slot).is_pile() {
            Some(common::gathering::Activity::Pickup)
        } else {
            common::gathering::work(cover, slot).map(common::gathering::Activity::Work)
        };
        let position = activity
            .filter(|_| !working)
            .and_then(|activity| stand_point(position.tile, position.offset, facing, (q, r), slot, activity, &looters.ground.map, &nntree))
            .map_or(position, |stand| stepped(position, stand, &looters.ground.map));
        if cover.content(slot).is_pile() {
            if looters.piles.cells(tile, ent, &looters.windows).iter().all(Option::is_none) {
                info!("gather: {ent} asked for the piles on {tile:?}, which holds none it may take");
                continue;
            }
            looters.open(ent, tile);
            if !working {
                show(ent, Some(common::gathering::Activity::Pickup), &mut looters.commands);
            } else if facing != heading {
                // Turning to the pile leaves the work
                stop(ent, true, &mut looters.commands);
            }
        } else if let Some(work) = common::gathering::work(cover, slot) {
            if working {
                continue;
            }
            let until = now + std::time::Duration::from_millis(common::gathering::WORK_MS);
            looters.commands.entity(ent).insert(Working { tile, slot, until });
            show(ent, Some(common::gathering::Activity::Work(work)), &mut looters.commands);
        } else {
            info!("gather: {ent} asked for slot {slot} of {tile:?}, which holds nothing gatherable");
            continue;
        }
        looters.commands.entity(ent).insert(Stance::new(position, facing, now));
        if let Ok((_, mut heading, mut turn, mut at, ..)) = players.get_mut(ent) {
            turn.heading = facing;
            *heading = facing;
            *at = position;
        }
    }
}

/// Ends each player's work: broken off where it has left its stance; done
/// when its time is up, when what it worked on is gathered,
/// if it is still there and in reach. Its yield lies at once, kept for
/// it: on the pile of its kind it keeps there already, or as a new one in
/// the slot the gather freed; and its window opens on the tile.
pub fn finish_work(
    mut looters: Looters,
    time: Res<Time>,
    mut players: Query<(Entity, &Loc, &Heading, &Position, &Working, &mut Stance, Has<Looting>)>,
) {
    let now = Moment::ZERO + time.elapsed();
    for (ent, loc, heading, position, working, mut stance, looting) in &mut players {
        if !stance.kept(*position, *heading, now) {
            stop(ent, looting, &mut looters.commands);
            continue;
        }
        if now < working.until {
            continue;
        }
        let Working { tile, slot, .. } = *working;
        let (q, r) = (tile.q, tile.r);
        let harvest = looters.ground.on(tile).and_then(|cover| common::gathering::harvest(cover, slot));
        let Some(harvest) = harvest.filter(|_| in_reach(**loc, *heading, q, r)) else {
            info!("gather: {ent} finished on slot {slot} of {tile:?}, which it can no longer gather");
            stop(ent, looting, &mut looters.commands);
            continue;
        };
        info!("gather: {ent} gathered {} {:?} from slot {slot} of {tile:?}", harvest.amount, harvest.material);
        let stack = harvest.stack();
        let own = (0..common::TILE_SLOTS as usize)
            .find(|&k| looters.piles.0.get(&(tile, k)).is_some_and(|pile| pile.lot.joins(stack.into()) && pile.kept_for == Some(ent)));
        match own.and_then(|k| looters.piles.0.get_mut(&(tile, k))) {
            Some(pile) => {
                pile.lot.grow(stack.count);
                looters.ground.set_on(&mut looters.writer, tile, harvest.cover);
            }
            None => {
                looters.piles.0.insert((tile, harvest.freed), Pile { lot: stack.into(), kept_for: Some(ent) });
                looters.ground.set_on(&mut looters.writer, tile, common::gathering::left(harvest.cover, harvest.freed, harvest.material));
            }
        }
        looters.moved(stack, Holder::World, Holder::Pile(tile, own.unwrap_or(harvest.freed)), Cause::Gather);
        stop(ent, true, &mut looters.commands);
        looters.open(ent, tile);
    }
}

/// Breaks off the work of each player something lands on.
pub fn interrupt_work(mut commands: Commands, mut reader: MessageReader<Do>, working: Query<Has<Looting>, With<Working>>) {
    for message in reader.read() {
        let Do { event: Event::Resolved { target: Some(struck), outcome: Outcome::Landed, .. } } = message else { continue };
        if let Ok(looting) = working.get(*struck) {
            stop(*struck, looting, &mut commands);
        }
    }
}

/// Takes what a player asks from the tile its window is open on: the pile
/// in one slot or every pile it may take, a stack as far as the bag has
/// room and weight for, a piece where it has both. A pile emptied frees its slot, and every window on the
/// tile shows what is left.
pub fn try_take(mut reader: MessageReader<Try>, mut looters: Looters, mut players: Query<(&Equipment, &mut Inventory, &Looting, &Character)>) {
    for message in reader.read() {
        let Try { event: Event::Take { ent, slot } } = message else { continue };
        let (ent, slot) = (*ent, *slot);
        let Ok((worn, mut bag, looting, &Character(who))) = players.get_mut(ent) else { continue };
        let tile = looting.tile;
        let cells = looters.piles.cells(tile, ent, &looters.windows);
        let chosen: Vec<usize> = match slot {
            Some(slot) if (slot as usize) < cells.len() => vec![slot as usize],
            Some(_) => continue,
            None => (0..cells.len()).collect(),
        };
        let Some(before) = looters.ground.on(tile) else { continue };
        let mut cover = before;
        let mut taken = false;
        for slot in chosen {
            let Some(lying) = cells[slot] else { continue };
            let (took, left) = match lying {
                Lot::Stack(stack) => {
                    let count = stack.count.min(bag.room_for(worn, stack.kind));
                    if count == 0 {
                        continue;
                    }
                    let took = common::Stack { kind: stack.kind, count };
                    bag.add(took);
                    (Lot::Stack(took), (count < stack.count).then_some(Lot::Stack(common::Stack { kind: stack.kind, count: stack.count - count })))
                }
                Lot::Piece(item) if bag.takes(worn, item.piece) => {
                    bag.items.push(item);
                    (lying, None)
                }
                Lot::Piece(_) => continue,
            };
            taken = true;
            looters.moved(took, Holder::Pile(tile, slot), Holder::Character(who), Cause::Take);
            match (left, looters.piles.0.get_mut(&(tile, slot))) {
                (Some(left), Some(pile)) => pile.lot = left,
                _ => {
                    looters.piles.0.remove(&(tile, slot));
                    cover = common::gathering::emptied(cover, slot);
                }
            }
        }
        if !taken {
            continue;
        }
        if cover != before {
            looters.ground.set_on(&mut looters.writer, tile, cover);
        } else {
            looters.ground.piled(tile);
        }
        looters.writer.write(Do { event: Event::Inventory { ent, bag: bag.clone() } });
        looters.refresh(tile, None);
    }
}

/// Closes each window its player asks to close, or whose player has left
/// its stance, and lets go of what it kept there.
pub fn close_windows(
    mut reader: MessageReader<Try>,
    mut looters: Looters,
    time: Res<Time>,
    mut players: Query<(Entity, &Position, &Heading, &Looting, &mut Stance, Has<Working>)>,
) {
    let now = Moment::ZERO + time.elapsed();
    let asked: Vec<Entity> = reader
        .read()
        .filter_map(|m| match m.event {
            Event::CloseLoot { ent } => Some(ent),
            _ => None,
        })
        .collect();
    for (ent, position, heading, looting, mut stance, working) in &mut players {
        if stance.kept(*position, *heading, now) && !asked.contains(&ent) {
            continue;
        }
        looters.release(ent, looting.tile);
        looters.close(ent, working);
    }
}

/// Where a drop lands among `tiles`, each with its cover: the slot
/// nearest `from`, xz from the centre of tile `frame`, of those holding a
/// pile it `joins`, or else the free slot nearest it, with its tile's
/// cover. The flag says it lands on a pile already lying there.
fn landing(
    tiles: &[(Qrz, common::Cover)],
    joins: impl Fn(PileKey) -> bool,
    frame: (i32, i32),
    from: Vec2,
) -> Option<(Qrz, common::Cover, usize, bool)> {
    let slots = || tiles.iter().flat_map(|&(tile, cover)| (0..common::TILE_SLOTS as usize).map(move |k| (tile, cover, k)));
    let nearest = |fits: &dyn Fn(Qrz, common::Cover, usize) -> bool| {
        let distance = |(tile, cover, k): (Qrz, common::Cover, usize)| Vec2::from(common_bevy::geometry::slot_point(cover, (tile.q, tile.r), k, frame)).distance_squared(from);
        slots().filter(|&(tile, cover, k)| fits(tile, cover, k)).min_by(|&a, &b| distance(a).total_cmp(&distance(b)))
    };
    let onto = nearest(&|tile, _, k| joins((tile, k)));
    let free = || nearest(&|_, cover, k| cover.content(k) == common::Content::Empty);
    onto.map(|(tile, cover, k)| (tile, cover, k, true)).or_else(|| free().map(|(tile, cover, k)| (tile, cover, k, false)))
}

/// The six columns round one.
const AROUND: [(i32, i32); 6] = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, -1), (-1, 1)];

/// Lays what a player drops from its bag, from where it stands
/// ([`Looters::lay`]): so many of a stack as it holds, or a piece it owns
/// and does not wear. Where nowhere takes it, the bag keeps it.
pub fn try_drop(mut reader: MessageReader<Try>, mut looters: Looters, mut players: Query<(&Loc, &Position, &Equipment, &mut Inventory, &Character)>) {
    for message in reader.read() {
        let Try { event: Event::Drop { ent, lot } } = message else { continue };
        let (ent, lot) = (*ent, *lot);
        let Ok((loc, position, worn, mut bag, &Character(who))) = players.get_mut(ent) else { continue };
        let lot = match lot {
            Lot::Stack(stack) => Lot::Stack(common::Stack { kind: stack.kind, count: stack.count.min(bag.count(stack.kind)) }),
            Lot::Piece(item) => Lot::Piece(item),
        };
        let held = match lot {
            Lot::Stack(stack) => stack.count > 0,
            Lot::Piece(item) => bag.bagged(worn).any(|bagged| bagged == item),
        };
        if !held {
            continue;
        }
        let Some((tile, slot)) = looters.lay(lot, **loc, (position.tile.q, position.tile.r), position.offset.xz(), Some(ent)) else {
            info!("drop: {ent} at ({}, {}) has nowhere to drop {lot:?}", loc.q, loc.r);
            continue;
        };
        match lot {
            Lot::Stack(stack) => {
                bag.remove(stack.kind, stack.count);
            }
            Lot::Piece(item) => {
                bag.take_out(worn, item);
            }
        }
        looters.writer.write(Do { event: Event::Inventory { ent, bag: bag.clone() } });
        looters.moved(lot, Holder::Character(who), Holder::Pile(tile, slot), Cause::Drop);
        info!("drop: {ent} dropped {lot:?} in slot {slot} of {tile:?}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use common::{summary::{sample_offsets, summarize}, Content, Cover};

    /// A wood of one pine to a tile, everywhere.
    struct Wood;
    impl SummarySource for Wood {
        fn sample(&self, _: i32, _: i32) -> Option<TileSample> {
            Some(TileSample { z: 0, water: None, cover: Cover::NONE.with(0, Content::Pine) })
        }
    }

    /// A summary reads its samples as players left them: a tree felled on
    /// a tile no part is read at leaves it be, one felled on a sample comes
    /// off its part's canopy, and a reading taken before the change keeps
    /// the changes as they stood. Each change is kept fresh, before and
    /// after, until the summaries take it.
    #[test]
    fn a_summary_reads_its_samples_as_players_left_them() {
        let r = 4;
        let pines = |cell: Option<common::summary::SummaryCell>| -> u16 {
            cell.expect("every sample is there").canopy.iter().map(|part| part.share(Content::Pine)).sum()
        };
        let a_site = common::cover::CANOPY_WHOLE / common::SITES.len() as u16;
        let generated = pines(summarize(r, 0, 0, &Wood));
        let pine = Cover::NONE.with(0, Content::Pine);
        let mut changes = WorldChanges::default();

        changes.set(Qrz { q: 1, r: 1, z: 0 }, true, pine, Cover::NONE);
        assert_eq!(pines(summarize(r, 0, 0, &changes.over(Wood))), generated, "no part is read at (1, 1)");

        let before = changes.over(Wood);
        let (dq, dr) = sample_offsets(r)[2];
        changes.set(Qrz { q: dq, r: dr, z: 0 }, true, pine, Cover::NONE);
        assert_eq!(pines(summarize(r, 0, 0, &changes.over(Wood))), generated - a_site, "the felled sample is off the canopy");
        assert_eq!(pines(summarize(r, 0, 0, &before)), generated, "a reading already out keeps what it set out with");
        let fresh = changes.take_fresh();
        assert_eq!(fresh.iter().map(|c| (c.tile.q, c.tile.r)).collect::<Vec<_>>(), vec![(1, 1), (dq, dr)]);
        assert!(fresh.iter().all(|c| c.before == pine && c.after == Cover::NONE));
        assert!(changes.take_fresh().is_empty());
    }

    /// Where changes are kept, a chunk is held only once recalled, and is
    /// asked after once however often it is asked; where they are not,
    /// every chunk is held from the start.
    #[test]
    fn a_kept_chunk_is_held_once_recalled_and_asked_after_once() {
        let chunk = ChunkId(3, -1);
        let mut changes = WorldChanges::default();
        assert!(changes.holds(chunk), "nothing kept, every chunk held");
        assert!(changes.take_wanted().is_empty());

        changes.keep();
        assert!(!changes.holds(chunk) && !changes.holds(chunk));
        assert_eq!(changes.take_wanted(), vec![chunk]);
        assert!(!changes.holds(chunk));
        assert!(changes.take_wanted().is_empty(), "asked after once while the recall is out");
        changes.recalled(chunk);
        assert!(changes.holds(chunk));
    }

    /// A recalled cover is laid as a fresh change from the tile as it
    /// stands, once however often it arrives, and never over a chunk held
    /// here, whose own changes are newer.
    #[test]
    fn a_recalled_change_is_laid_once_and_never_over_a_held_chunk() {
        let pine = Cover::NONE.with(0, Content::Pine);
        let stump = common::gathering::harvest(pine, common::SITE_SLOTS[0][0]).expect("a pine is felled").cover;
        let generated = |_| Some((pine, true));
        let (near, far) = (Qrz { q: 5, r: 5, z: 3 }, Qrz { q: 40, r: 40, z: 3 });
        let mut changes = WorldChanges::default();
        changes.keep();

        changes.recall([(near, stump)], generated);
        changes.recall([(near, stump)], generated);
        assert_eq!(changes.take_fresh(), vec![Change { tile: near, before: pine, after: stump }]);

        let held = loc_to_chunk(far);
        changes.recalled(held);
        changes.set(far, true, pine, Cover::NONE);
        changes.take_fresh();
        changes.recall([(far, stump)], generated);
        assert!(changes.take_fresh().is_empty());
        assert_eq!(changes.get(far), Some(Cover::NONE), "the held chunk keeps its own");
    }

    /// A change kept at a tile under rock is laid over that tile alone:
    /// the ground open to the sky over it stands as it was, no summary
    /// reads it, and one kept where the column has no tile is not laid.
    #[test]
    fn a_change_under_rock_is_that_tiles_alone() {
        let pine = Cover::NONE.with(0, Content::Pine);
        let pile = common::gathering::left(Cover::NONE, 3, common::Material::Limestone);
        let (ground, floor, nowhere) = (Qrz { q: 2, r: 2, z: 20 }, Qrz { q: 2, r: 2, z: 5 }, Qrz { q: 2, r: 2, z: 0 });
        let generated = |tile: Qrz| match tile.z {
            20 => Some((pine, true)),
            5 => Some((Cover::NONE, false)),
            _ => None,
        };
        let mut changes = WorldChanges::default();
        changes.keep();
        changes.recall([(floor, pile), (nowhere, pile)], generated);

        let tile = |cover| EntityType::Decorator(Decorator { cover, is_solid: true });
        assert_eq!(changes.laid_over(floor, tile(Cover::NONE)), tile(pile));
        assert_eq!(changes.laid_over(ground, tile(pine)), tile(pine), "the ground over it stands as it was");
        assert_eq!((changes.get(nowhere), changes.len()), (None, 1), "nothing is laid where the column has no tile");
        assert!(changes.take_fresh().is_empty(), "the summaries take the open ground's changes alone");
        assert_eq!(changes.over(Wood).cover(1, 2, 2), Wood.cover(1, 2, 2));
    }

    /// What one standing under a roof lays lies on the floor it stands
    /// on, and what one on the ground over that lays lies there: each
    /// tile's pile is its own.
    #[test]
    fn a_lot_laid_under_a_roof_lies_on_the_floor_under_it() {
        use bevy::ecs::system::RunSystemOnce;
        let map = Map::new(qrz::Map::new(common::grid::HEX_RADIUS, common::grid::RISE));
        let bare = EntityType::Decorator(Decorator { cover: Cover::NONE, is_solid: true });
        for (q, r) in std::iter::once((0, 0)).chain(AROUND) {
            map.insert(Qrz { q, r, z: 20 }, bare);
            map.insert_under(Qrz { q, r, z: 5 }, bare, 12);
        }
        let mut world = World::new();
        world.insert_resource(map);
        world.init_resource::<WorldChanges>();
        world.init_resource::<Piles>();
        world.init_resource::<Messages<Do>>();
        world.init_resource::<Messages<TileChanged>>();
        world.init_resource::<Messages<Moved>>();
        let stone = common::Stack { kind: common::Stackable::Material(common::Material::Limestone), count: 2 };
        let mut lay = |at: Qrz| world.run_system_once(move |mut looters: Looters| looters.lay(stone, at, (0, 0), Vec2::ZERO, None)).unwrap();

        let (floor, ground) = (Qrz { q: 0, r: 0, z: 5 }, Qrz { q: 0, r: 0, z: 20 });
        let (under, slot) = lay(floor + Qrz::Z).expect("the floor takes it");
        assert_eq!(under, floor);
        let (over, _) = lay(ground + Qrz::Z).expect("the ground takes it");
        assert_eq!(over, ground);

        let map = world.resource::<Map>();
        assert!(map.cover_on(floor).content(slot).is_pile(), "the floor's own slot holds it");
        let piles = world.resource::<Piles>();
        assert_eq!(piles.held((floor, slot)), Some(stone.into()));
        assert_eq!(piles.0.len(), 2, "one pile on each tile");
        let changes = world.resource::<WorldChanges>();
        assert!(changes.get(floor).is_some() && changes.get(ground).is_some());
    }

    fn lying(kind: common::Stackable, count: u32) -> Pile {
        Pile { lot: common::Stack { kind, count }.into(), kept_for: None }
    }

    /// A drop goes onto the pile it joins, or else to the free slot
    /// nearest the player; tiles with neither take nothing.
    #[test]
    fn a_drop_lands_on_its_pile_or_the_nearest_free_slot() {
        let softwood = common::Stackable::Material(common::Material::Softwood);
        let stone = common::Stackable::Material(common::Material::Limestone);
        let (tile, frame) = (Qrz { q: 3, r: -2, z: 0 }, (3, -2));
        let cover = common::gathering::left(Cover::NONE.with_boulder(0), 4, common::Material::Softwood);
        let mut piles = Piles::default();
        piles.0.insert((tile, 4), lying(softwood, 4));
        let here = [(tile, cover)];
        let piles = &piles;
        let of = |kind| move |key| piles.held(key).is_some_and(|lying| lying.joins(common::Stack { kind, count: 1 }.into()));

        assert_eq!(landing(&here, of(softwood), frame, Vec2::ZERO), Some((tile, cover, 4, true)));

        let free = |k: usize| cover.content(k) == Content::Empty;
        for k in (0..common::TILE_SLOTS as usize).filter(|&k| free(k)) {
            let at = Vec2::from(common_bevy::geometry::slot_point(cover, frame, k, frame));
            assert_eq!(landing(&here, of(stone), frame, at), Some((tile, cover, k, false)), "standing on free slot {k}");
        }

        let full = (0..common::TILE_SLOTS as usize).fold(cover, |c, k| if free(k) { c.with_boulder(k) } else { c });
        assert_eq!(landing(&[(tile, full)], of(stone), frame, Vec2::ZERO), None);
        assert_eq!(landing(&[(tile, full)], of(softwood), frame, Vec2::ZERO), Some((tile, full, 4, true)));
    }

    /// A piece joins no pile, not even one of its own make: it lies in a
    /// free slot of its own, and a tile with none takes none.
    #[test]
    fn a_dropped_piece_takes_a_slot_of_its_own() {
        use common_bevy::components::equipment::{Item, Piece};
        let vest = Lot::from(Item::of(Piece::named("ranger-vest"), 2));
        let (tile, frame) = (Qrz { q: 3, r: -2, z: 0 }, (3, -2));
        let cover = vest.left(Cover::NONE, 4);
        let mut piles = Piles::default();
        piles.lay((tile, 4), vest);
        let piles = &piles;
        let joins = |key| piles.held(key).is_some_and(|lying| lying.joins(vest));

        let (_, _, slot, onto) = landing(&[(tile, cover)], joins, frame, Vec2::ZERO).expect("a free slot");
        assert!(slot != 4 && !onto);
        let full = (0..common::TILE_SLOTS as usize).fold(cover, |c, k| if k == 4 { c } else { c.with_boulder(k) });
        assert_eq!(landing(&[(tile, full)], joins, frame, Vec2::ZERO), None);
    }

    /// What a full tile cannot take spills to the tiles round it: onto a
    /// pile it joins there before any free slot, and into the free slot
    /// nearest the player among them all.
    #[test]
    fn a_drop_spills_to_the_nearest_slot_round_a_full_tile() {
        let stone = common::Stackable::Material(common::Material::Limestone);
        let round = AROUND.map(|(q, r)| (Qrz { q, r, z: 0 }, Cover::NONE));
        let none = |_| false;
        let (east, _, _, onto) = landing(&round, none, (0, 0), Vec2::new(0.4, 0.0)).expect("a free slot lies round it");
        assert!(!onto);
        let (west, ..) = landing(&round, none, (0, 0), Vec2::new(-0.4, 0.0)).expect("a free slot lies round it");
        assert_ne!(east, west, "it falls on the side the player stands toward");

        let mut piles = Piles::default();
        piles.0.insert((west, 3), lying(stone, 1));
        let cover = common::gathering::left(Cover::NONE, 3, common::Material::Limestone);
        let round = round.map(|(tile, bare)| (tile, if tile == west { cover } else { bare }));
        let joins = |key| piles.held(key).is_some();
        assert_eq!(landing(&round, joins, (0, 0), Vec2::new(0.4, 0.0)), Some((west, cover, 3, true)));
    }

    /// A clearing takes every tree and boulder within its radius, leaves
    /// a stump for each tree and no pile, and touches nothing past it.
    #[test]
    fn a_clearing_takes_what_stands_within_its_radius() {
        let wood = |_: i32, _: i32| (7, Cover::NONE.with(0, Content::Pine).with_boulder(4).with_rock(common::Rock::Limestone));
        let changes = WorldChanges::clearing(wood, (10, -4), 2, false);
        assert_eq!(changes.len(), 19, "a radius of 2 is 19 tiles");
        assert_eq!(changes.fresh.len(), 19, "each one a change for the summaries to take");
        let cleared = changes.get(Qrz { q: 12, r: -6, z: 7 }).expect("the open ground there is cleared");
        assert_eq!(cleared.content(common::SITE_SLOTS[0][0]), Content::PineStump);
        let felled = common::gathering::harvest(Cover::NONE.with(0, Content::Pine).with_rock(common::Rock::Limestone), common::SITE_SLOTS[0][0]).unwrap().cover;
        assert_eq!(cleared, felled, "nothing but the stump stands, and nothing lies");
        assert!(!changes.tiles.contains_key(&(13, -4)), "three tiles out is untouched");
    }

    /// A fading clearing takes every tree at its centre, fewer toward its
    /// edge, and the same trees every time.
    #[test]
    fn a_fading_clearing_thins_toward_its_edge() {
        let wood = |_: i32, _: i32| (0, Cover::NONE.with(0, Content::Pine));
        let radius = 20;
        let changes = WorldChanges::clearing(wood, (0, 0), radius, true);
        assert!(changes.tiles.contains_key(&(0, 0)), "the centre falls");
        let felled_at = |d: i32| {
            let ring: Vec<(i32, i32)> = (-d..=d)
                .flat_map(|q| (-d..=d).map(move |r| (q, r)))
                .filter(|&(q, r)| qrz::hex_distance((q, r), (0, 0)) == d)
                .collect();
            ring.iter().filter(|tile| changes.tiles.contains_key(tile)).count() as f64 / ring.len() as f64
        };
        let (inner, outer) = (felled_at(3), felled_at(radius - 2));
        assert!(inner > 0.6 && outer < 0.4, "{inner} near the centre, {outer} near the edge");
        assert_eq!(WorldChanges::clearing(wood, (0, 0), radius, true).tiles, changes.tiles);
    }
}
