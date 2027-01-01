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
};

use bevy::{ecs::system::SystemParam, prelude::*};
use common::gathering::Activity;
use common_bevy::{
    bridge::{Built, Piece},
    chunk::{loc_to_chunk, ChunkId},
    components::{
        entity_type::{actor::ActorIdentity, decorator::Decorator, EntityType},
        equipment::{Equipment, Inventory, Lot},
        heading::Heading,
        position::Position,
        resources::RespawnTimer,
        Loc,
    },
    message::{Do, Event, Outcome, Try},
    settings::{Setting, Settings},
    moment::Moment,
    resources::map::Map,
    systems::{movement::{floats, stand_point, stepped}, When},
};
use qrz::Qrz;

use crate::systems::{
    actor::VisibleChunkCache,
    building::Job,
    characters::Character,
    economy::{Cause, Holder, Moved},
};

/// Every tile players have changed, as its cover now stands. A tile is its
/// generated cover with its change laid over: whatever builds a tile for
/// the map or the wire takes it through [`WorldChanges::laid_over`]. A
/// tile is a point, so a change under rock is that tile's and never the
/// ground's over it.
///
/// Where changes outlive the server, a chunk's arrive when it is recalled:
/// a chunk is built only once [`WorldChanges::holds`] it.
///
/// What players built of bridges is here with them, and known whole
/// from the first: a deck is a tile the world has none of, laid over the
/// column its chunk is built with.
#[derive(Resource, Default)]
pub struct WorldChanges {
    tiles: Columns,
    /// How much of each bridge is built, by the cells of the islands it joins.
    bridges: HashMap<Joins, Built>,
    /// The bridges built on since [`WorldChanges::take_bridged`].
    bridged: HashSet<Joins>,
    /// The chunks whose kept changes are laid here, where changes are kept;
    /// none where every change was made in this run, and every chunk's are.
    recalled: Option<HashSet<ChunkId>>,
    /// Chunks asked after and not yet recalled.
    wanted: HashSet<ChunkId>,
    /// Chunks first asked after since the wanted were last taken.
    newly_wanted: Vec<ChunkId>,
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

/// The two islands a bridge joins, by their cells, as its crossing has them.
pub type Joins = [world::CellId; 2];

/// A tile with nothing on it.
pub const BARE: EntityType = EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: true });

impl WorldChanges {
    /// The tile `typ` at `qrz` as players have left it.
    pub fn laid_over(&self, qrz: Qrz, typ: EntityType) -> EntityType {
        match (typ, self.get(qrz)) {
            (EntityType::Decorator(d), Some(cover)) => EntityType::Decorator(Decorator { cover, ..d }),
            _ => typ,
        }
    }

    /// How much is built of the bridge that joins `of`.
    pub fn built(&self, of: Joins) -> Built {
        self.bridges.get(&of).copied().unwrap_or_default()
    }

    /// Every bridge anything is built of.
    pub fn bridges(&self) -> impl Iterator<Item = Joins> + '_ {
        self.bridges.keys().copied()
    }

    /// Stands a bridge kept from an earlier run as far as it was built.
    pub fn recall_bridge(&mut self, of: Joins, built: Built) {
        self.bridges.insert(of, built);
    }

    /// The bridges built on since the last call.
    pub fn take_bridged(&mut self) -> HashSet<Joins> {
        std::mem::take(&mut self.bridged)
    }

    /// The cover players left on the tile at `tile`, where they changed
    /// it.
    pub fn get(&self, tile: Qrz) -> Option<common::Cover> {
        self.tiles.get(&(tile.q, tile.r))?.iter().find(|laid| laid.z == tile.z).map(|laid| laid.cover)
    }

    /// The cover players left on column `(q, r)`'s ground open to the sky,
    /// where they changed it.
    pub fn over(&self, q: i32, r: i32) -> Option<common::Cover> {
        self.tiles.get(&(q, r))?.iter().find(|laid| laid.open).map(|laid| laid.cover)
    }

    /// The cover players left on the open ground of every column they
    /// changed within `reach` tiles of `centre`.
    pub fn about(&self, centre: (i32, i32), reach: i32) -> HashMap<(i32, i32), common::Cover> {
        let within = self.tiles.iter().filter(|(&column, _)| qrz::hex_distance(column, centre) <= reach);
        within.filter_map(|(&column, laid)| Some((column, laid.iter().find(|laid| laid.open)?.cover))).collect()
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

    /// Lays each kept cover in `kept` over its tile, where it differs from
    /// the tile as it stands here, what `generated` gives where it is
    /// unchanged: its cover as the world made it and whether it is its
    /// column's open ground, none where the column has no tile there, on
    /// which nothing is laid. None on a chunk held here either, whose
    /// changes are newer than any kept.
    pub fn recall(&mut self, kept: impl IntoIterator<Item = (Qrz, common::Cover)>, generated: impl Fn(Qrz) -> Option<(common::Cover, bool)>) {
        for (tile, cover) in kept {
            let held = self.recalled.as_ref().is_some_and(|recalled| recalled.contains(&loc_to_chunk(tile)));
            let Some((made, open)) = generated(tile) else { continue };
            if !held && self.get(tile).unwrap_or(made) != cover {
                self.set(tile, open, cover);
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
    /// the clearing thins out into the wood the same way every time.
    /// `ground_at` gives a column's open ground, its level and its cover.
    pub fn clearing(ground_at: impl Fn(i32, i32) -> (i32, common::Cover), (q, r): (i32, i32), radius: i32, fades: bool) -> Self {
        let mut changes = Self::default();
        for dq in -radius..=radius {
            for dr in (-radius).max(-dq - radius)..=radius.min(-dq + radius) {
                let (z, generated) = ground_at(q + dq, r + dr);
                let distance = Qrz { q: q + dq, r: r + dr, z: 0 }.flat_distance(&Qrz { q, r, z: 0 });
                let chance = if fades { 1.0 - distance as f64 / (radius + 1) as f64 } else { 1.0 };
                let cleared = (0..common::TILE_SLOTS as usize)
                    .filter(|&k| generated.content(k) != common::Content::Spanned && common::cover::roll(q + dq, r + dr, k) < chance)
                    .fold(generated, |cover, k| common::gathering::harvest(cover, k).map_or(cover, |h| h.cover));
                if cleared != generated {
                    changes.set(Qrz { q: q + dq, r: r + dr, z }, true, cleared);
                }
            }
        }
        changes
    }

    /// Lays `after` over the tile at `tile`: `open` where it is its
    /// column's ground open to the sky.
    fn set(&mut self, tile: Qrz, open: bool, after: common::Cover) {
        let column = self.tiles.entry((tile.q, tile.r)).or_default();
        column.retain(|laid| laid.z != tile.z);
        column.push(Laid { z: tile.z, open, cover: after });
    }
}

/// A pile: the stack or the piece lying in one slot of a tile, since when on
/// the calendar, and the player it is kept for: who gathered it and has its loot
/// window open on the tile still, or whom it fell to from a creature, `until`
/// when at the latest.
#[derive(Clone, Copy, Debug)]
struct Pile {
    lot: Lot,
    since: When,
    kept_for: Option<Entity>,
    until: Option<Moment>,
}

impl Pile {
    /// One that is anyone's from `since`.
    fn of(lot: impl Into<Lot>, since: When) -> Pile {
        Pile { lot: lot.into(), since, kept_for: None, until: None }
    }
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

    /// What the pile at `key` holds, and since when it has lain.
    pub fn lies(&self, key: PileKey) -> Option<(Lot, When)> {
        self.0.get(&key).map(|pile| (pile.lot, pile.since))
    }

    /// Lays `lot` at `key` at `when` as a pile that is anyone's, on the
    /// cover's pile there.
    pub fn lay(&mut self, key: PileKey, lot: impl Into<Lot>, when: When) {
        self.0.insert(key, Pile::of(lot, when));
    }

    /// Takes up every pile on the tile at `tile`, each with its slot. The
    /// tile's cover is the caller's to change.
    pub fn taken_up(&mut self, tile: Qrz) -> Vec<(usize, Lot)> {
        (0..common::TILE_SLOTS as usize).filter_map(|slot| Some((slot, self.0.remove(&(tile, slot))?.lot))).collect()
    }

    /// Lays a kept pile holding `lot` at `key`, anyone's, which has lain
    /// there since `since`, where none lies already.
    pub fn recall(&mut self, key: PileKey, lot: Lot, since: When) {
        self.0.entry(key).or_insert(Pile::of(lot, since));
    }

    /// What `ent` may take at `key`, or anyone may where it is none: the
    /// pile there, unless it is kept for another player.
    fn open_to(&self, key: PileKey, ent: Option<Entity>) -> Option<Lot> {
        self.0.get(&key).filter(|pile| pile.kept_for.is_none_or(|keeper| Some(keeper) == ent)).map(|pile| pile.lot)
    }

    /// What `ent`'s window on the tile at `tile` shows.
    fn cells(&self, tile: Qrz, ent: Entity) -> Cells {
        std::array::from_fn(|slot| self.open_to((tile, slot), Some(ent)))
    }
}

/// Players changed the tile at `tile`: what stands on it, or what a pile
/// on it holds.
#[derive(Message, Clone, Copy, Debug)]
pub struct TileChanged {
    pub tile: Qrz,
}

/// What a player is at: a work, and a loot window open on a tile. Both
/// are taken up where it stands and given up as it leaves there
/// ([`leave_off`]). It is changed in place and never put on or taken off,
/// so whatever asks in a frame hears what was last taken up in it.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Hands {
    pub work: Option<Working>,
    /// The tile its loot window is open on. The window shows the tile's
    /// piles, to any number of players at once.
    window: Option<Qrz>,
    /// How it stood as it last took up either.
    stance: Option<Stance>,
    /// What it placed to be built and has not built yet.
    pub placed: Option<Placed>,
}

/// A thing a player placed to be built, which it works on whenever it stands by
/// it (`building::work_on_placed`), until it stands. It is let go as another is
/// placed, as the player is struck, and as it goes far off.
#[derive(Clone, Copy, Debug)]
pub struct Placed {
    pub task: Task,
    pub site: common::building::Site,
    /// Where the player stands, and since when.
    pub still: Option<(Position, Moment)>,
}

impl Hands {
    /// Sets a player standing at `at` and `facing` to `work`.
    pub fn take_up(&mut self, work: Working, at: Position, facing: Heading, now: Moment) {
        self.work = Some(work);
        self.stance = Some(Stance { at, facing, began: now });
    }

    /// Has a player build `task` once it stands by `site`.
    pub fn place(&mut self, task: Task, site: common::building::Site) {
        self.placed = Some(Placed { task, site, still: None });
    }

    /// Whether its loot window is open.
    pub fn looting(&self) -> bool {
        self.window.is_some()
    }

    /// What it is seen at: its work, or stooped to the pile its window is
    /// open on, or neither and with a thing placed.
    fn shows(&self) -> Option<Activity> {
        self.work.map(|work| work.shows).or(self.window.map(|_| Activity::Pickup)).or(self.placed.map(|placed| Activity::Placed(placed.site)))
    }

    /// Whether its window is open on another tile than its work is on.
    fn turned_away(&self) -> bool {
        self.work.zip(self.window).is_some_and(|(work, window)| !matches!(work.task, Task::Gather { tile, .. } if tile == window))
    }
}

/// The work a player is at, done at `until`. Leaving its [`Stance`] or
/// being struck breaks it off with nothing done.
#[derive(Clone, Copy, Debug)]
pub struct Working {
    pub task: Task,
    /// What the player is seen at meanwhile.
    pub shows: Activity,
    pub until: Moment,
}

#[derive(Clone, Copy, Debug)]
pub enum Task {
    /// Gathering slot `slot` of the tile at `tile`.
    Gather { tile: Qrz, slot: usize },
    /// `job` on column `(q, r)`.
    Build { q: i32, r: i32, job: Job },
    /// Building `piece` of the bridge that joins `of`.
    Bridge { of: Joins, piece: Piece },
}

/// Where a player stood and faced as it last began a work or opened its
/// loot window, which moving from there or turning from that facing
/// breaks off. While it settles (`activation::SETTLE`) the stance follows
/// it instead: the walk under way at the press is still arriving then.
#[derive(Clone, Copy, Debug)]
struct Stance {
    at: Position,
    facing: Heading,
    began: Moment,
}

impl Stance {
    /// Whether a player at `position` facing `heading` at `now` has kept
    /// it.
    fn kept(&mut self, position: Position, heading: Heading, now: Moment) -> bool {
        if now.since(self.began) < common_bevy::components::activation::SETTLE {
            (self.at, self.facing) = (position, heading);
        }
        self.at == position && self.facing == heading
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

    /// A change on the tile at `tile` that left its cover as it was: to
    /// what a pile there holds, or whose its construct is.
    pub(crate) fn altered(&mut self, tile: Qrz) {
        self.changed.write(TileChanged { tile });
    }

    /// The map the ground is read from.
    pub fn map(&self) -> &Map {
        &self.map
    }

    /// Builds `piece` of the bridge that joins `of`, its deck on each of
    /// `decks`, a tile and how far its surface runs from its level, for every
    /// client holding the chunk of any.
    pub fn bridge(&mut self, writer: &mut MessageWriter<Do>, of: Joins, piece: Piece, decks: Vec<(Qrz, i8)>) {
        let built = self.changes.built(of).with(piece);
        self.changes.bridges.insert(of, built);
        self.changes.bridged.insert(of);
        for &(tile, fine) in &decks {
            self.map.deck(tile, fine, BARE);
        }
        for (holder, cache) in &self.holders {
            if decks.iter().any(|(tile, _)| cache.sent.contains(&loc_to_chunk(*tile))) {
                writer.write(Do { event: Event::Decked { ent: holder, decks: decks.clone() } });
            }
        }
    }

    /// How much is built of the bridge that joins `of`.
    pub fn built(&self, of: Joins) -> Built {
        self.changes.built(of)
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
        self.changes.set(tile, open, cover);
        let chunk = loc_to_chunk(tile);
        for (holder, cache) in &self.holders {
            if cache.sent.contains(&chunk) {
                writer.write(Do { event: Event::CoverChanged { ent: holder, tile, cover } });
            }
        }
    }
}

/// What an actor is seen doing, as those who saw it begin were told; one
/// who meets it later is sent it with the rest of the actor (`world::Synced`).
#[derive(Component, Clone, Copy, Debug)]
pub struct Doing(pub common::gathering::Activity);

/// Has `ent` seen doing `activity`, or nothing.
pub fn show(ent: Entity, activity: Option<common::gathering::Activity>, commands: &mut Commands) {
    if let Ok(mut actor) = commands.get_entity(ent) {
        match activity {
            Some(activity) => actor.try_insert(Doing(activity)),
            None => actor.try_remove::<Doing>(),
        };
    }
    commands.write_message(Do { event: Event::Activity { ent, activity } });
}

/// What players do to the piles and each other's windows on them.
#[derive(SystemParam)]
pub struct Looters<'w, 's> {
    writer: MessageWriter<'w, Do>,
    piles: ResMut<'w, Piles>,
    ground: Ground<'w, 's>,
    hands: Query<'w, 's, (Entity, &'static mut Hands)>,
    moved: MessageWriter<'w, Moved>,
    pub(crate) settings: Res<'w, Settings>,
    pub(crate) clock: Clock<'w>,
}

/// What time it is: on the calendar, which what is kept goes by, and on the
/// server's own clock, which what is not does.
#[derive(SystemParam)]
pub struct Clock<'w> {
    runtime: Res<'w, combat::RunTime>,
    time: Res<'w, Time>,
}

impl Clock<'_> {
    pub fn when(&self) -> When {
        self.runtime.when(&self.time)
    }

    pub fn now(&self) -> Moment {
        Moment::ZERO + self.time.elapsed()
    }
}

impl Looters<'_, '_> {
    /// Opens `ent`'s loot window on `tile`, held by the stance the player
    /// has. A window it had open elsewhere closes, and what it kept there
    /// is let go.
    fn open(&mut self, ent: Entity, tile: Qrz) {
        let Ok((_, mut hands)) = self.hands.get_mut(ent) else { return };
        if let Some(was) = hands.window.replace(tile).filter(|&was| was != tile) {
            self.release(ent, was);
        }
        self.join(tile);
        let cells = self.piles.cells(tile, ent);
        self.writer.write(Do { event: Event::Loot { ent, cells: Some(cells) } });
    }

    /// Shuts `ent`'s window, where it has one open, which shows it nothing
    /// more: the tile it was open on, where what it kept is still its own.
    fn shut(&mut self, ent: Entity) -> Option<Qrz> {
        let tile = self.hands.get_mut(ent).ok()?.1.window.take()?;
        self.writer.write(Do { event: Event::Loot { ent, cells: None } });
        Some(tile)
    }

    /// Shuts `ent`'s window and lets go of what it kept there.
    fn close(&mut self, ent: Entity) {
        if let Some(tile) = self.shut(ent) {
            self.release(ent, tile);
        }
    }

    /// Tells each player with a window on `tile`, but `skip`, what it now
    /// shows, and closes one it shows nothing.
    fn refresh(&mut self, tile: Qrz, skip: Option<Entity>) {
        let open: Vec<Entity> = self.hands.iter().filter(|(ent, hands)| hands.window == Some(tile) && Some(*ent) != skip).map(|(ent, _)| ent).collect();
        for ent in open {
            let cells = self.piles.cells(tile, ent);
            if cells.iter().all(Option::is_none) {
                self.shut(ent);
            } else {
                self.writer.write(Do { event: Event::Loot { ent, cells: Some(cells) } });
            }
        }
    }

    /// Lets go of every pile on `tile` kept for `ent`: each is anyone's,
    /// and joins the tile's pile of its kind where one lies. Everyone
    /// else with a window there sees them.
    fn release(&mut self, ent: Entity, tile: Qrz) {
        for slot in 0..common::TILE_SLOTS as usize {
            if let Some(pile) = self.piles.0.get_mut(&(tile, slot)).filter(|pile| pile.kept_for == Some(ent)) {
                (pile.kept_for, pile.until) = (None, None);
            }
        }
        self.join(tile);
        self.refresh(tile, Some(ent));
    }

    /// Joins each pile on `tile` that is anyone's to the first of its kind
    /// there.
    fn join(&mut self, tile: Qrz) {
        let Some(before) = self.ground.on(tile) else { return };
        let mut cover = before;
        for slot in 1..common::TILE_SLOTS as usize {
            let Some(Lot::Stack(stack)) = self.piles.open_to((tile, slot), None) else { continue };
            let Some(onto) = (0..slot).find(|&onto| self.piles.open_to((tile, onto), None).is_some_and(|lot| lot.joins(stack.into()))) else { continue };
            self.piles.0.remove(&(tile, slot));
            if let Some(pile) = self.piles.0.get_mut(&(tile, onto)) {
                pile.lot.grow(stack.count);
                pile.since = self.clock.when();
            }
            cover = common::gathering::emptied(cover, slot);
            self.moved.write(Moved::stack(stack, Holder::Pile(tile, slot), Holder::Pile(tile, onto), Cause::LetGo));
        }
        if cover != before {
            self.ground.set_on(&mut self.writer, tile, cover);
        }
    }

    /// Lays `lot` down by one standing at `at`, at `from`, xz from the
    /// centre of tile `frame`, on the tile it stands on: a stack onto a
    /// pile of its kind there that `taker` may take from, or anyone may
    /// where there is none, or else, as a piece always does, as a new
    /// pile in the tile's free slot nearest; a tile with neither spills
    /// it the same way onto the tiles round it that it meets within a
    /// step of its height. A tile whose water floats a player takes
    /// nothing, since none takes it up from there. Every window open where
    /// it lands shows it. None where the map does not hold the tile or
    /// none of those takes it, and nothing is laid.
    pub(crate) fn lay(&mut self, lot: impl Into<Lot>, at: Qrz, frame: (i32, i32), from: Vec2, taker: Option<Entity>) -> Option<PileKey> {
        let lot = lot.into();
        let map = &self.ground.map;
        let here = map.stood(at)?;
        let cover = self.ground.on(here)?;
        let draft = ActorIdentity::Player(common_bevy::components::look::People::default()).draft(None);
        let shallow = |tile: Qrz| !floats(tile, draft, map);
        let own: Vec<(Qrz, common::Cover)> = shallow(here).then_some((here, cover)).into_iter().collect();
        let round: Vec<(Qrz, common::Cover)> = AROUND
            .iter()
            .filter_map(|&(dq, dr)| {
                let tile = map.stood(Qrz { q: at.q + dq, r: at.r + dr, z: at.z })?;
                (common::grid::walked(tile.z, here.z) && shallow(tile)).then_some((tile, self.ground.on(tile)?))
            })
            .collect();
        let joins = |key| self.piles.open_to(key, taker).is_some_and(|lying| lying.joins(lot));
        let (tile, cover, slot, onto) = landing(&own, joins, frame, from).or_else(|| landing(&round, joins, frame, from))?;
        if onto {
            if let (Some(pile), Lot::Stack(stack)) = (self.piles.0.get_mut(&(tile, slot)), lot) {
                pile.lot.grow(stack.count);
                pile.since = self.clock.when();
            }
            self.ground.altered(tile);
        } else {
            self.piles.lay((tile, slot), lot, self.clock.when());
            self.ground.set_on(&mut self.writer, tile, lot.left(cover, slot));
        }
        self.refresh(tile, None);
        Some((tile, slot))
    }

    /// Keeps the pile at `key` for `ent` alone for `Setting::LootKept`, or
    /// until it lets go.
    pub(crate) fn keep(&mut self, (tile, slot): PileKey, ent: Entity) {
        let until = self.clock.now() + self.settings.lasts(Setting::LootKept);
        if let Some(pile) = self.piles.0.get_mut(&(tile, slot)) {
            (pile.kept_for, pile.until) = (Some(ent), Some(until));
        }
        self.refresh(tile, None);
    }

    /// Announces that `lot` went from one holder to another.
    pub(crate) fn moved(&mut self, lot: impl Into<Lot>, from: Holder, to: Holder, cause: Cause) {
        self.moved.write(Moved::lot(lot.into(), from, to, cause));
    }
}

/// What came loose about the tile stood on at `at` by `cause`, to lie on
/// the ground there: each lot, and who held it until then.
#[derive(Message, Clone, Debug)]
pub struct Spilled {
    pub at: Qrz,
    pub held: Vec<(Lot, Holder)>,
    pub cause: Cause,
}

/// Lays what came loose as a drop is laid ([`Looters::lay`]), anyone's.
/// What nowhere there takes is lost. A window on a tile whose piles it
/// was shows them no more.
pub fn spill(mut reader: MessageReader<Spilled>, mut looters: Looters) {
    for Spilled { at, held, cause } in reader.read() {
        for &(lot, from) in held {
            let to = looters.lay(lot, *at, (at.q, at.r), Vec2::ZERO, None).map_or(Holder::World, |(tile, slot)| Holder::Pile(tile, slot));
            looters.moved(lot, from, to, *cause);
            info!("spill: {lot:?} of {from:?} is with {to:?} now");
            if let Holder::Pile(tile, _) = from {
                looters.refresh(tile, None);
            }
        }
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
    mut players: Query<(&Loc, &mut Heading, &mut common_bevy::components::Turn, &mut Position, Option<&EntityType>, Option<&common_bevy::components::status::Status>, &common_bevy::components::AirTime)>,
) {
    let now = Moment::ZERO + time.elapsed();
    for message in reader.read() {
        let Try { event: Event::Gather { ent, q, r, slot } } = message else { continue };
        let (ent, q, r, slot) = (*ent, *q, *r, *slot as usize);
        let Ok(((loc, heading, _, position, typ, status, air), working)) = players.get(ent).and_then(|player| Ok((player, looters.hands.get(ent)?.1.work.is_some()))) else {
            warn!("gather: {ent} is not a player");
            continue;
        };
        let draft = ActorIdentity::draft_of(typ, status);
        if common_bevy::systems::movement::swimming(*position, draft, &looters.ground.map) {
            info!("gather: {ent} asked swimming");
            continue;
        }
        if air.state == common_bevy::components::Air::Gliding {
            info!("gather: {ent} asked gliding");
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
            Some(Activity::Pickup)
        } else {
            common::gathering::work(cover, slot).map(Activity::Work)
        };
        let position = activity
            .filter(|_| !working)
            .and_then(|activity| stand_point(position.tile, position.offset, facing, (q, r), slot, activity, &looters.ground.map))
            .map_or(position, |stand| stepped(position, stand, &looters.ground.map));
        if cover.content(slot).is_pile() {
            if looters.piles.cells(tile, ent).iter().all(Option::is_none) {
                info!("gather: {ent} asked for the piles on {tile:?}, which holds none it may take");
                continue;
            }
            looters.open(ent, tile);
            if let Ok((_, mut hands)) = looters.hands.get_mut(ent) {
                // Turning to the pile leaves the work
                hands.work = hands.work.filter(|_| facing == heading);
                hands.stance = Some(Stance { at: position, facing, began: now });
            }
        } else if let Some(shows) = common::gathering::work(cover, slot) {
            if working {
                continue;
            }
            let until = now + looters.settings.lasts(Setting::WorkTime);
            if let Ok((_, mut hands)) = looters.hands.get_mut(ent) {
                hands.take_up(Working { task: Task::Gather { tile, slot }, shows: Activity::Work(shows), until }, position, facing, now);
            }
        } else {
            info!("gather: {ent} asked for slot {slot} of {tile:?}, which holds nothing gatherable");
            continue;
        }
        if let Ok((_, mut heading, mut turn, mut at, ..)) = players.get_mut(ent) {
            turn.heading = facing;
            *heading = facing;
            *at = position;
        }
    }
}

/// Ends each player's gather as its time is up: what it worked on is
/// gathered, if it is still there and in reach. Its yield lies at once, kept for
/// it: on the pile of its kind it keeps there already, or as a new one in
/// the slot the gather freed; and its window opens on the tile.
pub fn finish_work(
    mut looters: Looters,
    time: Res<Time>,
    players: Query<(&Loc, &Heading)>,
) {
    let now = Moment::ZERO + time.elapsed();
    let done: Vec<(Entity, Qrz, usize)> = looters
        .hands
        .iter_mut()
        .filter_map(|(ent, mut hands)| {
            let Some(Working { task: Task::Gather { tile, slot }, until, .. }) = hands.work else { return None };
            (now >= until).then(|| hands.work = None)?;
            Some((ent, tile, slot))
        })
        .collect();
    for (ent, tile, slot) in done {
        let Ok((loc, heading)) = players.get(ent) else { continue };
        let (q, r) = (tile.q, tile.r);
        let harvest = looters.ground.on(tile).and_then(|cover| common::gathering::harvest(cover, slot));
        let Some(harvest) = harvest.filter(|_| in_reach(**loc, *heading, q, r)) else {
            info!("gather: {ent} finished on slot {slot} of {tile:?}, which it can no longer gather");
            continue;
        };
        let stack = harvest.stack(looters.settings.get(harvest.amount) as u32);
        info!("gather: {ent} gathered {} {:?} from slot {slot} of {tile:?}", stack.count, harvest.material);
        let own = (0..common::TILE_SLOTS as usize)
            .find(|&k| looters.piles.0.get(&(tile, k)).is_some_and(|pile| pile.lot.joins(stack.into()) && pile.kept_for == Some(ent)));
        match own.and_then(|k| looters.piles.0.get_mut(&(tile, k))) {
            Some(pile) => {
                pile.lot.grow(stack.count);
                looters.ground.set_on(&mut looters.writer, tile, harvest.cover);
            }
            None => {
                let pile = Pile { kept_for: Some(ent), ..Pile::of(stack, looters.clock.when()) };
                looters.piles.0.insert((tile, harvest.freed), pile);
                looters.ground.set_on(&mut looters.writer, tile, common::gathering::left(harvest.cover, harvest.freed, harvest.material));
            }
        }
        looters.moved(stack, Holder::World, Holder::Pile(tile, own.unwrap_or(harvest.freed)), Cause::Gather);
        looters.open(ent, tile);
    }
}

/// Lets go of what was kept for a player long enough, and clears what has lain
/// for `Setting::PileLasts`. What lies where the map holds no tile waits until
/// it does, since its cover is to be changed with it.
pub fn decay(mut looters: Looters) {
    let (when, now, lasts) = (looters.clock.when(), looters.clock.now(), looters.settings.lasts(Setting::PileLasts));
    let loosed: std::collections::BTreeSet<(Entity, (i32, i32, i32))> =
        looters.piles.0.iter().filter(|(_, pile)| pile.until.is_some_and(|until| until <= now)).filter_map(|(&(tile, _), pile)| Some((pile.kept_for?, (tile.q, tile.r, tile.z)))).collect();
    for (ent, (q, r, z)) in loosed {
        looters.release(ent, Qrz { q, r, z });
    }
    let gone: Vec<PileKey> = looters.piles.0.iter().filter(|(_, pile)| when.since(pile.since) >= lasts).map(|(&key, _)| key).collect();
    for (tile, slot) in gone {
        let Some(cover) = looters.ground.on(tile) else { continue };
        let Some(pile) = looters.piles.0.remove(&(tile, slot)) else { continue };
        looters.ground.set_on(&mut looters.writer, tile, common::gathering::emptied(cover, slot));
        looters.moved(pile.lot, Holder::Pile(tile, slot), Holder::World, Cause::Decay);
        looters.refresh(tile, None);
    }
}

/// Breaks off the work of each player something lands on, and what it had
/// placed.
pub fn interrupt_work(mut reader: MessageReader<Do>, mut players: Query<&mut Hands>) {
    for message in reader.read() {
        let Do { event: Event::Resolved { target: Some(struck), outcome: Outcome::Landed, .. } } = message else { continue };
        if let Ok(mut hands) = players.get_mut(*struck) {
            (hands.work, hands.placed) = (None, None);
        }
    }
}

/// Takes what a player asks from the tile its window is open on: the pile
/// in one slot or every pile it may take, a stack as far as the bag has
/// room and weight for, a piece where it has both. A pile emptied frees its slot, and every window on the
/// tile shows what is left.
pub fn try_take(mut reader: MessageReader<Try>, mut looters: Looters, mut players: Query<(&Equipment, &mut Inventory, &Character)>) {
    for message in reader.read() {
        let Try { event: Event::Take { ent, slot } } = message else { continue };
        let (ent, slot) = (*ent, *slot);
        let Ok((worn, mut bag, &Character(who))) = players.get_mut(ent) else { continue };
        let Some(tile) = looters.hands.get(ent).ok().and_then(|(_, hands)| hands.window) else { continue };
        let cells = looters.piles.cells(tile, ent);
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
                    let count = stack.count.min(bag.room_for(worn, stack.kind, &looters.settings));
                    if count == 0 {
                        continue;
                    }
                    let took = common::Stack { kind: stack.kind, count };
                    bag.add(took);
                    (Lot::Stack(took), (count < stack.count).then_some(Lot::Stack(common::Stack { kind: stack.kind, count: stack.count - count })))
                }
                Lot::Piece(item) if bag.takes(worn, item.piece, &looters.settings) => {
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
            looters.ground.altered(tile);
        }
        looters.writer.write(Do { event: Event::Inventory { ent, bag: bag.clone() } });
        looters.refresh(tile, None);
    }
}

/// Breaks off what each player is at as it leaves its stance or falls, its
/// work and its loot window. A window closes too as its player asks, and as it
/// takes up a work elsewhere.
pub fn leave_off(mut reader: MessageReader<Try>, mut looters: Looters, time: Res<Time>, players: Query<(&Position, &Heading, Has<RespawnTimer>)>) {
    let now = Moment::ZERO + time.elapsed();
    let mut closing: Vec<Entity> = reader
        .read()
        .filter_map(|m| match m.event {
            Event::CloseLoot { ent } => Some(ent),
            _ => None,
        })
        .collect();
    for (ent, mut hands) in &mut looters.hands {
        let Ok((position, heading, fallen)) = players.get(ent) else { continue };
        let left = hands.stance.as_mut().is_some_and(|stance| fallen || !stance.kept(*position, *heading, now));
        if left {
            (hands.work, hands.stance) = (None, None);
        }
        if fallen {
            hands.placed = None;
        }
        if left || hands.turned_away() {
            closing.push(ent);
        }
    }
    for ent in closing {
        looters.close(ent);
    }
}

/// Lets go of what a player leaving the world kept where its window is
/// open.
pub fn let_go(gone: On<Remove<Hands>>, mut looters: Looters) {
    if let Some(tile) = looters.hands.get(gone.entity).ok().and_then(|(_, hands)| hands.window) {
        looters.release(gone.entity, tile);
    }
}

/// Has each player seen at what it is at.
pub fn show_hands(mut commands: Commands, players: Query<(Entity, &Hands, Option<&Doing>)>) {
    for (ent, hands, doing) in &players {
        if hands.shows() != doing.map(|doing| doing.0) {
            show(ent, hands.shows(), &mut commands);
        }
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
    use common::gathering::Work;
    use common::{Content, Cover};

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

    /// A recalled cover is laid over the tile as it stands, and never over
    /// a chunk held here, whose own changes are newer.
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
        assert_eq!((changes.get(near), changes.len()), (Some(stump), 1));

        let held = loc_to_chunk(far);
        changes.recalled(held);
        changes.set(far, true, Cover::NONE);
        changes.recall([(far, stump)], generated);
        assert_eq!(changes.get(far), Some(Cover::NONE), "the held chunk keeps its own");
    }

    /// A change kept at a tile under rock is laid over that tile alone:
    /// the ground open to the sky over it stands as it was, and one kept
    /// where the column has no tile is not laid.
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
            map.insert_under(q, r, common::grid::Floor { ground: common::grid::Ground::level(5), roof: 12.into(), water: None }, bare);
        }
        let mut world = World::new();
        world.insert_resource(map);
        world.init_resource::<WorldChanges>();
        world.init_resource::<Piles>();
        world.init_resource::<Settings>();
        clocked(&mut world);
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

    /// Nothing is laid where a player would swim: a drop there spills to
    /// the nearest shallows, and the bag keeps it where there are none.
    #[test]
    fn nothing_is_laid_in_deep_water() {
        use bevy::ecs::system::RunSystemOnce;
        let bare = EntityType::Decorator(Decorator { cover: Cover::NONE, is_solid: true });
        let stone = common::Stack { kind: common::Stackable::Material(common::Material::Limestone), count: 2 };
        let laid = |shallow: Option<(i32, i32)>| {
            let map = Map::new(qrz::Map::new(common::grid::HEX_RADIUS, common::grid::RISE));
            for (q, r) in std::iter::once((0, 0)).chain(AROUND) {
                map.insert(Qrz { q, r, z: 0 }, bare);
                map.set_water(Qrz { q, r, z: 0 }, Some(if shallow == Some((q, r)) { 0 } else { 6 }));
            }
            let mut world = World::new();
            world.insert_resource(map);
            world.init_resource::<WorldChanges>();
            world.init_resource::<Piles>();
            world.init_resource::<Settings>();
            clocked(&mut world);
            world.init_resource::<Messages<Do>>();
            world.init_resource::<Messages<TileChanged>>();
            world.init_resource::<Messages<Moved>>();
            world.run_system_once(move |mut looters: Looters| looters.lay(stone, Qrz { q: 0, r: 0, z: 1 }, (0, 0), Vec2::ZERO, None)).unwrap().map(|(tile, _)| (tile.q, tile.r))
        };
        assert_eq!(laid(None), None);
        assert_eq!(laid(Some((1, 0))), Some((1, 0)));
        assert_eq!(laid(Some((0, 0))), Some((0, 0)));
    }

    /// What a player is at ends together as it leaves its stance: its
    /// window closes, what it kept is anyone's and joins the pile of its
    /// kind, and it is seen at nothing. A window closes too as its player
    /// works elsewhere, and what it kept is let go as it leaves the world.
    #[test]
    fn what_a_player_is_at_goes_as_it_leaves_its_stance() {
        use bevy::ecs::system::RunSystemOnce;
        let wood = common::Stackable::Material(common::Material::Softwood);
        let tile = Qrz { q: 1, r: 0, z: 0 };
        let world = || {
            let map = Map::new(qrz::Map::new(common::grid::HEX_RADIUS, common::grid::RISE));
            let piled = common::gathering::left(common::gathering::left(Cover::NONE, 2, common::Material::Softwood), 5, common::Material::Softwood);
            map.insert(tile, EntityType::Decorator(Decorator { cover: piled, is_solid: true }));
            let mut world = World::new();
            world.insert_resource(map);
            world.insert_resource(Time::<()>::default());
            world.init_resource::<WorldChanges>();
            world.init_resource::<Settings>();
            clocked(&mut world);
            world.init_resource::<Messages<Try>>();
            world.init_resource::<Messages<Do>>();
            world.init_resource::<Messages<TileChanged>>();
            world.init_resource::<Messages<Moved>>();
            world.add_observer(let_go);
            let mut piles = Piles::default();
            piles.0.insert((tile, 2), lying(wood, 4));
            let player = world.spawn((Position::at_tile(Qrz { q: 0, r: 0, z: 1 }), Heading::default(), Hands::default())).id();
            piles.0.insert((tile, 5), Pile { kept_for: Some(player), ..lying(wood, 3) });
            world.insert_resource(piles);
            let stance = Stance { at: Position::at_tile(Qrz { q: 0, r: 0, z: 1 }), facing: Heading::default(), began: Moment::ZERO };
            *world.get_mut::<Hands>(player).unwrap() = Hands { work: None, window: Some(tile), stance: Some(stance), placed: None };
            (world, player)
        };
        let run = |world: &mut World| {
            world.run_system_once(leave_off).unwrap();
            world.run_system_once(show_hands).unwrap();
        };
        let held = |world: &World| [2, 5].map(|slot| world.resource::<Piles>().0.get(&(tile, slot)).map(|pile| (pile.lot, pile.kept_for)));
        let one = Some((common::Stack { kind: wood, count: 7 }.into(), None));
        let later = |world: &mut World| world.resource_mut::<Time>().advance_by(common_bevy::components::activation::SETTLE * 2);
        let working = |at: Qrz| Working { task: Task::Gather { tile: at, slot: 1 }, shows: Activity::Work(Work::Chop), until: Moment::ZERO };

        let (mut world_, player) = world();
        run(&mut world_);
        assert_eq!(world_.get::<Doing>(player).unwrap().0, Activity::Pickup);
        world_.get_mut::<Hands>(player).unwrap().work = Some(working(tile));
        run(&mut world_);
        assert_eq!(world_.get::<Doing>(player).unwrap().0, Activity::Work(Work::Chop));
        assert_eq!(world_.get::<Hands>(player).unwrap().window, Some(tile), "at work on the tile, its window there stays");
        later(&mut world_);
        world_.get_mut::<Position>(player).unwrap().offset.x += 1.0;
        run(&mut world_);
        let hands = *world_.get::<Hands>(player).unwrap();
        assert!(hands.work.is_none() && hands.window.is_none() && world_.get::<Doing>(player).is_none());
        assert_eq!(held(&world_), [one, None]);

        let (mut world_, player) = world();
        world_.get_mut::<Hands>(player).unwrap().work = Some(working(Qrz { q: 0, r: 1, z: 0 }));
        run(&mut world_);
        let hands = *world_.get::<Hands>(player).unwrap();
        assert!(hands.work.is_some() && hands.window.is_none(), "at work elsewhere, its window closes");
        assert_eq!(held(&world_), [one, None]);

        let (mut world_, player) = world();
        world_.despawn(player);
        assert_eq!(held(&world_), [one, None], "gone from the world, it keeps nothing");
    }

    /// The clocks a pile is laid by.
    fn clocked(world: &mut World) {
        world.init_resource::<combat::RunTime>();
        world.init_resource::<Time>();
    }

    /// What fell to a player is its alone until a while has passed, and what no
    /// one takes is gone in the end, its slot free again.
    #[test]
    fn what_lies_is_let_go_and_then_gone() {
        use bevy::ecs::system::RunSystemOnce;
        let tile = Qrz { q: 0, r: 0, z: 0 };
        let map = Map::new(qrz::Map::new(common::grid::HEX_RADIUS, common::grid::RISE));
        map.insert(tile, EntityType::Decorator(Decorator { cover: Cover::NONE, is_solid: true }));
        let mut world = World::new();
        world.insert_resource(map);
        world.init_resource::<WorldChanges>();
        world.init_resource::<Piles>();
        world.init_resource::<Settings>();
        clocked(&mut world);
        world.init_resource::<Messages<Do>>();
        world.init_resource::<Messages<TileChanged>>();
        world.init_resource::<Messages<Moved>>();
        let [own, other] = [(); 2].map(|_| world.spawn(Hands::default()).id());
        let vest = common_bevy::components::equipment::Item::of(common_bevy::components::equipment::Piece::named("ranger-vest"), 0);
        let key = world.run_system_once(move |mut looters: Looters| {
            let key = looters.lay(vest, tile + Qrz::Z, (0, 0), Vec2::ZERO, None).expect("it lies");
            looters.keep(key, own);
            key
        }).unwrap();
        let open = |world: &World| [own, other].map(|ent| world.resource::<Piles>().open_to(key, Some(ent)).is_some());
        let after = |world: &mut World, setting: Setting| {
            let lasts = world.resource::<Settings>().lasts(setting);
            world.resource_mut::<Time>().advance_by(lasts);
            world.run_system_once(decay).unwrap();
        };
        world.run_system_once(decay).unwrap();
        assert_eq!(open(&world), [true, false]);
        after(&mut world, Setting::LootKept);
        assert_eq!(open(&world), [true, true], "anyone's now");
        after(&mut world, Setting::PileLasts);
        assert_eq!(open(&world), [false, false]);
        assert_eq!(world.resource::<Map>().cover_on(tile), Cover::NONE, "its slot is free");
        let gone = world.resource_mut::<Messages<Moved>>().drain().last().expect("it is told of");
        assert_eq!((gone.to, gone.cause), (Holder::World, Cause::Decay));
    }

    fn lying(kind: common::Stackable, count: u32) -> Pile {
        Pile::of(common::Stack { kind, count }, When(0))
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
        piles.lay((tile, 4), vest, When(0));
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
            let ring: Vec<(i32, i32)> = Qrz::default().ring(d as u32).into_iter().map(|tile| (tile.q, tile.r)).collect();
            ring.iter().filter(|tile| changes.tiles.contains_key(tile)).count() as f64 / ring.len() as f64
        };
        let (inner, outer) = (felled_at(3), felled_at(radius - 2));
        assert!(inner > 0.6 && outer < 0.4, "{inner} near the centre, {outer} near the edge");
        assert_eq!(WorldChanges::clearing(wood, (0, 0), radius, true).tiles, changes.tiles);
    }
}
