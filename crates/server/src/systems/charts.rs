//! Cartography: a map held in the main hand charts the ground round its
//! holder. In the open that is the ground open to the sky, as far as the
//! holder sees other actors, and nothing of what is under it. Under rock it is
//! the floors within so many steps' walk ([`WALKED`]): a tunnel is on a map
//! once it is walked with the map in hand, and one hall under another once its
//! holder is down there. A map is a piece of
//! the kit's map kind and one of a kind, known by its own number
//! (`Item::map`): [`Charts`] holds what each number has charted.
//!
//! A map is a snapshot. Each chunk it holds is that chunk as it lay when
//! the map was last carried past it, and nothing changes it since but
//! being carried past again. Beside the maps, [`Charts`] holds the ground
//! as it lies now, open and under rock, for every chunk any map was ever charted from, kept up
//! as tiles change and read again the first time a run charts it: what a way found on a map is tried against
//! (`common_bevy::chart`).
//!
//! A player draws a blank map of fibre, or a copy of the map in its
//! hand: the copy is what that map is as it is copied, and each charts
//! on alone.
//!
//! What a map shows goes with the map: a player carrying one, in hand or
//! in its bag, is sent each chunk of it drawn down to a page
//! (`common_bevy::picture`), once, and again when the map charts it over
//! ([`Carried`]), so its client reads the map with nothing asked and a
//! chunk charted costs that chunk. A page says how its chunk joins
//! those beside it, so the client finds the ways between the map's hubs
//! itself; the server finds a way only as a wagon is sent by one.
//!
//! Every map is recalled as the server starts and held whole. Unbuilt:
//! recalling a map only once something reads it.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::Arc,
    time::Duration,
};

use bevy::prelude::*;
use common::Biome;
use common_bevy::{
    chart::{Chart, Leaf, Made, Stand},
    chunk::{calculate_visible_chunks, loc_to_chunk, ChunkId, CHUNK_RADIUS, CHUNK_SPACING},
    components::{
        behaviour::PlayerControlled,
        equipment::{make, Equipment, Inventory, Item, Piece, Slot, BAG_STACKS},
        Loc,
    },
    message::{Do, Event, Try},
    picture::{self, Page},
    resources::map::Map,
    systems::movement::is_full,
};
use qrz::Qrz;

use crate::{resources::islands::Islands, systems::{
    characters::Character,
    economy::{Cause, Holder, Moved, Thing},
    gathering::TileChanged,
}};

/// How many chunks out from its holder's a map charts: the reach a
/// player sees other actors at (`aoi::AOI_RADIUS`), in whole chunks.
const REACH: u8 = ((crate::systems::aoi::AOI_RADIUS - CHUNK_RADIUS + CHUNK_SPACING - 1) / CHUNK_SPACING) as u8;

/// How many steps from its holder a map charts the floors under rock: more
/// than a holder goes between two chartings, and little enough that no tunnel
/// but a short one is charted from its mouths alone.
const WALKED: u32 = 12;

/// The floors under rock a walk of [`WALKED`] steps from the floor `from`
/// meets without coming out under the sky, those that are full among them, by
/// chunk.
fn hollow(map: &Map, from: Qrz) -> HashMap<ChunkId, HashSet<Qrz>> {
    let mut met: HashMap<ChunkId, HashSet<Qrz>> = HashMap::from([(loc_to_chunk(from), HashSet::from([from]))]);
    let mut open = VecDeque::from([(from, 0)]);
    while let Some((at, steps)) = open.pop_front() {
        for (beside, _) in map.neighbors(at) {
            if map.under_rock(beside) && met.entry(loc_to_chunk(beside)).or_default().insert(beside) && steps + 1 < WALKED && !is_full(map, beside) {
                open.push_back((beside, steps + 1));
            }
        }
    }
    met
}

/// The number of the map `worn` has out, in its main hand.
pub fn held(worn: &Equipment) -> Option<u32> {
    worn.worn(Slot::MainHand).and_then(Item::map)
}

/// The number the ground as it lies now is kept under, as a map is
/// under its own: no map's.
pub const LIES: u32 = 0;

/// What every map has charted, by its number, and the ground as it lies
/// now.
#[derive(Resource, Default)]
pub struct Charts {
    maps: HashMap<u32, Chart>,
    lies: Chart,
    /// The chunks of `lies` read in this run. One kept from an earlier run may
    /// be of ground the world has no more.
    read: HashSet<ChunkId>,
    /// The numbers this server may still give a map: the next, and the
    /// one past the last.
    numbers: (u32, u32),
    /// Each leaf laid since the last call of [`Charts::take_changed`], by
    /// its map and chunk, and each map spent.
    changed: HashSet<(u32, ChunkId)>,
    spent: Vec<u32>,
    /// How many times each map has had a leaf laid on it in this run.
    laid: HashMap<u32, u32>,
}

impl Charts {
    /// Hands the server `run`, numbers no map has: the next maps made
    /// take them in turn.
    pub fn numbered(&mut self, run: std::ops::Range<u32>) {
        self.numbers = (run.start, run.end);
    }

    /// How many numbers the server still has to give.
    pub fn numbers_left(&self) -> u32 {
        self.numbers.1 - self.numbers.0
    }

    /// A new map, with nothing charted: its number, or none where the
    /// server has no number left to give.
    pub fn draw(&mut self) -> Option<u32> {
        let number = self.numbers.0;
        (number < self.numbers.1).then(|| {
            self.numbers.0 += 1;
            number
        })
    }

    /// Lays a leaf kept from an earlier run on map `number`, or on the
    /// ground as it lies now where the number is [`LIES`].
    pub fn recall(&mut self, number: u32, leaf: Leaf) {
        let chart = if number == LIES { &mut self.lies } else { self.maps.entry(number).or_default() };
        chart.lay(Arc::new(leaf));
    }

    /// [`Charts::recall`], for a leaf the store is to keep again as it
    /// now is.
    pub fn recall_changed(&mut self, number: u32, leaf: Leaf) {
        self.changed.insert((number, leaf.chunk()));
        self.recall(number, leaf);
    }

    /// Map `number` is used up: what it charted is forgotten.
    pub fn spend(&mut self, number: u32) {
        self.maps.remove(&number);
        self.changed.retain(|&(map, _)| map != number);
        self.spent.push(number);
    }

    /// Each leaf laid since the last call, by its map and chunk, the
    /// ground as it lies now under [`LIES`]; and each map spent.
    pub fn take_changed(&mut self) -> (Vec<(u32, ChunkId)>, Vec<u32>) {
        (self.changed.drain().collect(), std::mem::take(&mut self.spent))
    }

    /// Chunk `chunk` of map `number` as a store keeps it, or of the
    /// ground as it lies now where the number is [`LIES`].
    pub fn kept(&self, number: u32, chunk: ChunkId) -> Option<Vec<u8>> {
        let chart = if number == LIES { &self.lies } else { self.maps.get(&number)? };
        chart.leaf(chunk).map(|leaf| leaf.kept())
    }

    /// What map `number` has charted; none where it has charted nothing.
    pub fn map(&self, number: u32) -> Option<&Chart> {
        self.maps.get(&number)
    }

    /// The ground as it lies now, of every chunk a map was charted from.
    pub fn lies(&self) -> &Chart {
        &self.lies
    }

    /// A count that rises whenever map `number` charts: two readings
    /// that agree are of the same map unchanged.
    pub fn laid(&self, number: u32) -> u32 {
        self.laid.get(&number).copied().unwrap_or(0)
    }

    /// Makes map `copy` what map `of` is now. What either charts after
    /// leaves the other as it was.
    pub fn copy(&mut self, of: u32, copy: u32) {
        *self.laid.entry(copy).or_default() += 1;
        let chart = self.maps.get(&of).cloned().unwrap_or_default();
        self.changed.extend(chart.leaves().map(|leaf| (copy, leaf.chunk())));
        self.maps.insert(copy, chart);
    }

    /// Charts onto map `number` what its holder is shown at `at`, each tile as
    /// it lies now: in the open the open ground of every chunk in its reach,
    /// and under rock the floors a short walk off ([`hollow`]); of the chunks
    /// `map` holds whole. `made` says of a tile what the world made of it.
    /// Returns the chunks it charted anew or over.
    pub fn chart(&mut self, number: u32, map: &Map, made: &impl Fn(Qrz) -> Made, at: Qrz) -> Vec<ChunkId> {
        let Some(floor) = map.stood(at) else { return Vec::new() };
        let floors = map.under_rock(floor).then(|| hollow(map, floor));
        let chunks = floors.as_ref().map_or_else(|| calculate_visible_chunks(loc_to_chunk(at), REACH), |floors| floors.keys().copied().collect());
        let mut charted = Vec::new();
        for chunk in chunks {
            if !self.read.contains(&chunk) {
                self.read(map, made, chunk);
            }
            let Some(lies) = self.lies.leaf(chunk).filter(|_| self.read.contains(&chunk)).cloned() else { continue };
            let chart = self.maps.entry(number).or_default();
            let held = chart.leaf(chunk);
            if held.is_some_and(|held| Arc::ptr_eq(held, &lies)) {
                continue;
            }
            let shown = |tile: Qrz, stand: Stand| floors.as_ref().map_or(!stand.under, |floors| floors[&chunk].contains(&tile));
            let Some(leaf) = lies.shown(held.map(|held| &**held), shown).filter(|leaf| held.is_none_or(|held| **held != *leaf)) else { continue };
            // One that holds all there is shares it with the ground as it lies
            chart.lay(if leaf == *lies { lies } else { Arc::new(leaf) });
            self.changed.insert((number, chunk));
            *self.laid.entry(number).or_default() += 1;
            charted.push(chunk);
        }
        charted
    }

    /// Reads `chunk` as it lies now, where `map` holds it whole. Every map
    /// keeps it as charted.
    fn read(&mut self, map: &Map, made: &impl Fn(Qrz) -> Made, chunk: ChunkId) {
        let Some(leaf) = Leaf::read(map, chunk, made) else { return };
        self.read.insert(chunk);
        if self.lies.leaf(chunk).is_none_or(|lies| **lies != leaf) {
            self.lies.lay(Arc::new(leaf));
            self.changed.insert((LIES, chunk));
        }
    }

    /// [`Charts::read`], where any map was charted from it.
    fn relay(&mut self, map: &Map, made: &impl Fn(Qrz) -> Made, chunk: ChunkId) {
        if self.lies.leaf(chunk).is_some() {
            self.read(map, made, chunk);
        }
    }
}

/// How often a map in hand charts what is round a holder that stands still.
const CHARTS: Duration = Duration::from_secs(1);

/// The numbers of the maps a player carries, the one in its hand first.
fn carried(worn: &Equipment, bag: &Inventory) -> Vec<u32> {
    let mut maps: Vec<u32> = held(worn).into_iter().chain(bag.items.iter().copied().filter_map(Item::map)).collect();
    let mut seen = HashSet::new();
    maps.retain(|&number| seen.insert(number));
    maps
}

/// Charts the ground round every player holding a map onto that map, at each
/// step it takes, or a passage under rock a few tiles long is gone through
/// between two chartings.
pub fn chart(mut charts: ResMut<Charts>, map: Res<Map>, islands: Res<Islands>, time: Res<Time>, holders: Query<(Ref<Loc>, &Equipment), With<PlayerControlled>>, mut next: Local<Duration>) {
    let due = time.elapsed() >= *next;
    if due {
        *next = time.elapsed() + CHARTS;
    }
    for (loc, worn) in holders.iter().filter(|(loc, _)| due || loc.is_changed()) {
        let Some(number) = held(worn) else { continue };
        let charted = charts.chart(number, &map, &|tile| islands.made(tile), **loc);
        if !charted.is_empty() {
            debug!("charts: map {number} charted {} chunks round ({}, {})", charted.len(), loc.q, loc.r);
        }
    }
}

/// How often carriers are sent what they lack, how many chunks one is
/// sent each time, and how many go in a message.
const TOLD: Duration = Duration::from_millis(250);
const PAGES_AT_ONCE: usize = 512;
const PAGES_SENT: usize = 64;

/// What a player's client was last sent of one map it carries: each
/// chunk as it then lay, and the map's count of leaves laid when it had
/// them all.
#[derive(Default)]
struct Sent {
    chunks: HashMap<ChunkId, Arc<Leaf>>,
    whole: Option<u32>,
}

impl Sent {
    /// As many as `most` chunks of `chart` the client was not sent as
    /// the chart now holds them, taken as sent.
    fn news(&mut self, chart: &Chart, most: usize) -> Vec<Arc<Leaf>> {
        let news: Vec<Arc<Leaf>> = chart.leaves().filter(|leaf| !self.chunks.get(&leaf.chunk()).is_some_and(|sent| Arc::ptr_eq(sent, leaf))).take(most).cloned().collect();
        self.chunks.extend(news.iter().map(|leaf| (leaf.chunk(), leaf.clone())));
        news
    }
}

/// What a player's client was last sent of the maps it carries. It is
/// the player's while it is in the world: a client that comes again is
/// sent its maps again.
#[derive(Component, Default)]
pub struct Carried(HashMap<u32, Sent>);

/// Sends every player what its client lacks of the maps it carries,
/// once its client has loaded the world: what comes while it loads is
/// not read.
pub fn tell(
    mut commands: Commands,
    charts: Res<Charts>,
    islands: Res<Islands>,
    time: Res<Time>,
    mut players: Query<(Entity, &Equipment, &Inventory, Option<&mut Carried>), (With<PlayerControlled>, Without<crate::systems::renet::Arriving>)>,
    mut writer: MessageWriter<Do>,
    mut next: Local<Duration>,
) {
    if time.elapsed() < *next {
        return;
    }
    *next = time.elapsed() + TOLD;
    // A cell's biome is its cloud's, drawn anew at each asking
    let mut biomes: HashMap<Option<(i32, i32)>, Biome> = HashMap::new();
    for (ent, worn, bag, sent) in &mut players {
        let maps = carried(worn, bag);
        let Some(mut sent) = sent else {
            if !maps.is_empty() {
                commands.entity(ent).insert(Carried::default());
            }
            continue;
        };
        if sent.0.keys().any(|number| !maps.contains(number)) {
            sent.0.retain(|number, _| maps.contains(number));
        }
        let mut room = PAGES_AT_ONCE;
        for number in maps {
            let Some(chart) = charts.map(number) else { continue };
            let laid = charts.laid(number);
            if sent.0.get(&number).is_some_and(|sent| sent.whole == Some(laid)) {
                continue;
            }
            let sent = sent.0.entry(number).or_default();
            let news = sent.news(chart, room);
            if news.len() < room {
                sent.whole = Some(laid);
            }
            room -= news.len();
            for news in news.chunks(PAGES_SENT) {
                let (mut sketches, mut links, mut hollows, mut decks, mut hubs) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
                for (at, leaf) in news.iter().enumerate() {
                    let cell = leaf.highest().and_then(|(q, r)| islands.cell_of(q, r));
                    let biome = *biomes.entry(cell).or_insert_with(|| cell.and_then(|cell| islands.biome(cell)).unwrap_or(Biome::Meadow));
                    let page = Page::of(chart, leaf, biome);
                    sketches.push((leaf.chunk(), page.sketch));
                    links.extend(page.links.into_iter().map(|link| (at as u8, link)));
                    hollows.extend(page.hollows.into_iter().map(|hollow| (at as u8, hollow)));
                    decks.extend(page.decks.into_iter().map(|deck| (at as u8, deck)));
                    hubs.extend(picture::hubs(chart, leaf));
                }
                // One beside two chunks of these is said once
                hubs.sort_by_key(|hub| hub.0);
                hubs.dedup();
                writer.write(Do { event: Event::Charted { ent, map: number, sketches, links, hollows, decks, hubs } });
            }
        }
    }
}

/// The piece a map is, where the kit has one.
fn map_piece() -> Option<Piece> {
    Piece::all().find(|piece| piece.set().kind == common::kit::Kind::Map)
}

/// Answers each player that draws a map: a blank one, or a copy of the
/// map in its main hand, for the fibre a map takes, put in its bag. One
/// whose bag lacks the fibre or the room, or that copies with no map in
/// hand, draws nothing.
pub fn try_draw(
    mut reader: MessageReader<Try>,
    mut charts: ResMut<Charts>,
    settings: Res<common_bevy::settings::Settings>,
    mut players: Query<(&mut Inventory, &Equipment, &Character)>,
    mut writer: MessageWriter<Do>,
    mut moved: MessageWriter<Moved>,
) {
    for message in reader.read() {
        let Try { event: Event::Draw { ent, copy } } = message else { continue };
        let (ent, copy) = (*ent, *copy);
        let Ok((mut bag, worn, &Character(who))) = players.get_mut(ent) else { continue };
        let (Some(piece), cost) = (map_piece(), common::building::MAP_COST) else { continue };
        let of = held(worn);
        // Provided, the bag is given the fibre it lacks, once the map is one it may draw
        let short = if crate::systems::settlers::provided(&settings) { cost.count.saturating_sub(bag.count(cost.kind)) } else { 0 };
        let fibre = bag.count(cost.kind) + short;
        // The fibre spent frees a stack only where the bag held some, and
        // is left with none
        let room = bag.stacks(worn) < BAG_STACKS || (bag.count(cost.kind) > 0 && fibre == cost.count);
        if fibre < cost.count || !room || (copy && of.is_none()) {
            info!("charts: {ent} cannot draw a map");
            continue;
        }
        let Some(number) = charts.draw() else {
            warn!("charts: no number is left for the map {ent} would draw");
            continue;
        };
        if let Some(of) = of.filter(|_| copy) {
            charts.copy(of, number);
        }
        // The cut and the colouring both go on by one a map
        let map = Item { instance: Some(number), ..Item::of(piece, make(number as u8, number as u8)) };
        if short > 0 {
            let given = common::Stack { kind: cost.kind, count: short };
            bag.add(given);
            moved.write(Moved::stack(given, Holder::World, Holder::Character(who), Cause::Grant));
        }
        let spent = bag.remove(cost.kind, cost.count);
        bag.items.push(map);
        moved.write(Moved::stack(spent, Holder::Character(who), Holder::World, Cause::Draw));
        moved.write(Moved { what: Thing::Piece(map), count: 1, from: Holder::World, to: Holder::Character(who), cause: Cause::Draw });
        writer.write(Do { event: Event::Inventory { ent, bag: bag.clone() } });
        info!("charts: {ent} drew map {number}{}", if copy { ", a copy of the one in its hand" } else { "" });
    }
}

/// Keeps the ground as it lies now up with every tile that changes.
pub fn relay(mut charts: ResMut<Charts>, map: Res<Map>, islands: Res<Islands>, mut changed: MessageReader<TileChanged>, mut laid: MessageReader<Do>) {
    let tiles = changed.read().map(|changed| changed.tile).chain(laid.read().flat_map(|message| match &message.event {
        Event::CoverChanged { tile, .. } => vec![*tile],
        Event::Decked { decks, .. } => decks.iter().map(|(tile, _)| *tile).collect(),
        _ => Vec::new(),
    }));
    let chunks: HashSet<ChunkId> = tiles.map(loc_to_chunk).collect();
    for chunk in chunks {
        charts.relay(&map, &|tile| islands.made(tile), chunk);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use common_bevy::{
        chunk::chunk_tiles,
        components::entity_type::{decorator::Decorator, EntityType},
    };

    fn lay(map: &Map, chunk: ChunkId, cover: common::Cover) {
        for (q, r) in chunk_tiles(chunk) {
            map.insert(Qrz { q, r, z: 0 }, EntityType::Decorator(Decorator { cover, is_solid: true }));
        }
    }

    fn ground(reach: u8) -> Map {
        let map = Map::new(qrz::Map::new(1.0, 0.8));
        for chunk in calculate_visible_chunks(ChunkId(0, 0), reach) {
            lay(&map, chunk, common::Cover::NONE);
        }
        map
    }

    /// Where one stands in the middle of `chunk`, on the ground [`lay`] lays.
    fn on(chunk: ChunkId) -> Qrz {
        chunk.center() + Qrz::Z
    }

    /// No way runs anywhere, and nothing is hollowed out of the rock.
    const BARE: fn(Qrz) -> Made = |_| Made { road: false, bored: false };

    fn full() -> common::Cover {
        (0..common::TILE_SLOTS as usize).fold(common::Cover::NONE, |c, k| c.with_boulder(k))
    }

    /// A map charts every chunk in its holder's reach that the ground
    /// holds whole, once, and more as it is carried on.
    #[test]
    fn a_map_charts_its_holders_reach() {
        let map = ground(REACH + 1);
        let mut charts = Charts::default();
        let reach = calculate_visible_chunks(ChunkId(0, 0), REACH).len();
        assert_eq!(charts.chart(7, &map, &BARE, on(ChunkId(0, 0))).len(), reach);
        assert_eq!(charts.chart(7, &map, &BARE, on(ChunkId(0, 0))), vec![], "what is charted and unchanged is not charted again");
        assert_eq!(charts.map(7).map(Chart::len), Some(reach));
        let further = charts.chart(7, &map, &BARE, on(ChunkId(1, 0))).len();
        assert!(further > 0 && further < reach, "carried a chunk on it charts the new edge, as far as the ground is held");
        assert!(charts.map(8).is_none());
    }

    /// A chunk the ground holds only part of is left off the map.
    #[test]
    fn a_map_charts_only_whole_chunks() {
        let map = ground(0);
        map.insert(Qrz { q: ChunkId(1, 0).center().q, r: ChunkId(1, 0).center().r, z: 0 }, EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: true }));
        let mut charts = Charts::default();
        assert_eq!(charts.chart(1, &map, &BARE, on(ChunkId(0, 0))), vec![ChunkId(0, 0)]);
        assert!(charts.map(1).unwrap().leaf(ChunkId(1, 0)).is_none());
    }

    /// A map is a snapshot: ground that changes after it was charted
    /// leaves the map and its copies as they were, until one is carried
    /// past again, and then only that one.
    #[test]
    fn a_map_is_as_it_was_charted() {
        let map = ground(REACH);
        let mut charts = Charts::default();
        charts.chart(1, &map, &BARE, on(ChunkId(0, 0)));
        charts.copy(1, 2);
        let was = charts.map(1).unwrap().leaf(ChunkId(0, 0)).unwrap().clone();

        lay(&map, ChunkId(0, 0), full());
        charts.relay(&map, &BARE, ChunkId(0, 0));
        assert_ne!(**charts.lies().leaf(ChunkId(0, 0)).unwrap(), *was, "the ground as it lies has changed");
        assert_eq!(charts.map(1).unwrap().leaf(ChunkId(0, 0)), Some(&was), "and the map has not");

        assert_eq!(charts.chart(1, &map, &BARE, on(ChunkId(0, 0))), vec![ChunkId(0, 0)], "carried past again it charts the one chunk over");
        assert_ne!(charts.map(1).unwrap().leaf(ChunkId(0, 0)), Some(&was));
        assert_eq!(charts.map(2).unwrap().leaf(ChunkId(0, 0)), Some(&was), "its copy stays as copied");
    }

    /// A server gives each map it makes the next of its numbers, and
    /// none once they are out; what is charted, copied and spent is
    /// what the store is told of.
    #[test]
    fn maps_are_numbered_and_their_changes_kept() {
        let map = ground(0);
        let mut charts = Charts::default();
        assert_eq!(charts.draw(), None);
        charts.numbered(1024..1026);
        let (first, second) = (charts.draw().unwrap(), charts.draw().unwrap());
        assert_eq!((first, second, charts.draw()), (1024, 1025, None));

        charts.chart(first, &map, &BARE, on(ChunkId(0, 0)));
        charts.copy(first, second);
        let (mut laid, spent) = charts.take_changed();
        laid.sort_by_key(|&(number, _)| number);
        assert_eq!((laid, spent), (vec![(LIES, ChunkId(0, 0)), (first, ChunkId(0, 0)), (second, ChunkId(0, 0))], vec![]));
        let kept = charts.kept(second, ChunkId(0, 0)).unwrap();
        assert_eq!(Some(kept.clone()), charts.kept(LIES, ChunkId(0, 0)));

        charts.spend(second);
        assert_eq!(charts.take_changed(), (vec![], vec![second]));
        assert!(charts.map(second).is_none());

        let mut again = Charts::default();
        again.recall(first, Leaf::recalled(ChunkId(0, 0), &kept).unwrap());
        again.recall(LIES, Leaf::recalled(ChunkId(0, 0), &kept).unwrap());
        assert_eq!(again.chart(first, &map, &BARE, on(ChunkId(0, 0))), vec![], "a map recalled is as it was charted");
    }

    /// A map holds the hubs that stood as it was carried past: one
    /// founded since is on it only once it is carried past again, and
    /// never on a copy made before.
    #[test]
    fn a_map_holds_the_hubs_that_stood_as_it_was_charted() {
        let map = ground(REACH);
        let mut charts = Charts::default();
        charts.chart(1, &map, &BARE, on(ChunkId(0, 0)));
        charts.copy(1, 2);
        let hearth = common::building::Construct { kind: common::building::Kind::Hearth, of: common::Material::Sandstone }.raised(common::Cover::NONE).unwrap();
        map.insert(Qrz { q: 2, r: 1, z: 0 }, EntityType::Decorator(Decorator { cover: hearth, is_solid: true }));
        charts.relay(&map, &BARE, ChunkId(0, 0));
        assert_eq!(charts.map(1).unwrap().hearths().count(), 0, "the map is as it was charted");
        assert_eq!(charts.chart(1, &map, &BARE, on(ChunkId(0, 0))), vec![ChunkId(0, 0)]);
        assert_eq!(charts.map(1).unwrap().hearths().collect::<Vec<_>>(), vec![(2, 1)]);
        assert_eq!(charts.map(2).unwrap().hearths().count(), 0);
    }

    /// A carrier is sent each chunk of its map once, however the sending
    /// is cut up, and again only one the map has charted over since.
    #[test]
    fn a_carrier_is_sent_only_what_it_lacks() {
        let map = ground(REACH);
        let mut charts = Charts::default();
        charts.chart(1, &map, &BARE, on(ChunkId(0, 0)));
        let held = charts.map(1).unwrap().len();
        let mut sent = Sent::default();
        assert_eq!(sent.news(charts.map(1).unwrap(), 10).len(), 10);
        assert_eq!(sent.news(charts.map(1).unwrap(), usize::MAX).len(), held - 10);
        assert!(sent.news(charts.map(1).unwrap(), usize::MAX).is_empty());
        lay(&map, ChunkId(0, 0), full());
        charts.relay(&map, &BARE, ChunkId(0, 0));
        charts.chart(1, &map, &BARE, on(ChunkId(0, 0)));
        let news = sent.news(charts.map(1).unwrap(), usize::MAX);
        assert_eq!(news.iter().map(|leaf| leaf.chunk()).collect::<Vec<_>>(), vec![ChunkId(0, 0)]);
    }

    /// A map's count of what was laid on it rises as it charts and as
    /// it is made a copy, and stands while it charts nothing new: what
    /// what a carrier was sent is known stale by.
    #[test]
    fn a_map_counts_what_is_laid_on_it() {
        let map = ground(REACH + 1);
        let mut charts = Charts::default();
        assert_eq!(charts.laid(1), 0);
        charts.chart(1, &map, &BARE, on(ChunkId(0, 0)));
        let once = charts.laid(1);
        charts.chart(1, &map, &BARE, on(ChunkId(0, 0)));
        assert!(once > 0 && charts.laid(1) == once);
        charts.chart(1, &map, &BARE, on(ChunkId(1, 0)));
        assert!(charts.laid(1) > once);
        charts.copy(1, 2);
        assert!(charts.laid(2) > 0);
    }

    /// The ground, with a floor under each tile at each level `hollow` gives it.
    fn hollowed(reach: u8, hollow: impl Fn(i32, i32) -> Vec<i32>) -> Map {
        let map = ground(reach);
        for (q, r) in calculate_visible_chunks(ChunkId(0, 0), reach).into_iter().flat_map(chunk_tiles) {
            for z in hollow(q, r) {
                let floor = common::grid::Floor { ground: common::grid::Ground::level(z), roof: common::grid::Ground::level(z + common::grid::HEADROOM), water: None };
                map.insert_under(q, r, floor, EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: true }));
            }
        }
        map
    }

    /// The floors under rock a map holds.
    fn floors(charts: &Charts, number: u32) -> Vec<Qrz> {
        let leaves = charts.map(number).into_iter().flat_map(Chart::leaves);
        leaves.flat_map(|leaf| { let tiles: Vec<(i32, i32)> = chunk_tiles(leaf.chunk()).collect(); leaf.stands().filter(|(_, stand)| stand.under).map(|(at, stand)| Qrz { q: tiles[at].0, r: tiles[at].1, z: stand.z }).collect::<Vec<_>>() }).collect()
    }

    /// A map carried over a tunnel charts none of it, and carried through
    /// it charts it a short walk ahead of its holder, all of it once it has been
    /// walked; and what is open to the sky is not charted from in there.
    #[test]
    fn a_tunnel_is_charted_as_it_is_walked() {
        let map = hollowed(3, |q, r| if r == 0 && q.abs() <= 30 { vec![-20] } else { Vec::new() });
        let mut charts = Charts::default();
        let feet = |q: i32| Qrz { q, r: 0, z: -19 };
        charts.chart(1, &map, &BARE, on(ChunkId(0, 0)));
        assert!(floors(&charts, 1).is_empty(), "over it, it is not seen");

        assert!(!charts.chart(2, &map, &BARE, feet(-30)).is_empty());
        let mut seen: Vec<i32> = floors(&charts, 2).iter().map(|floor| floor.q).collect();
        seen.sort();
        assert_eq!(seen, (-30..=-30 + WALKED as i32).collect::<Vec<_>>());
        assert!(charts.map(2).unwrap().leaves().all(|leaf| leaf.stands().all(|(_, stand)| stand.under)), "no ground over it is charted from under it");
        for number in [1, 2] {
            for q in -30..=30 {
                charts.chart(number, &map, &BARE, feet(q));
            }
            assert_eq!(floors(&charts, number).len(), 61, "walked through, it is all there");
        }
        assert!(charts.chart(1, &map, &BARE, on(ChunkId(0, 0))).is_empty(), "and carried over it again it is not lost");
        assert!(Arc::ptr_eq(charts.map(1).unwrap().leaf(ChunkId(0, 0)).unwrap(), charts.lies().leaf(ChunkId(0, 0)).unwrap()));
    }

    /// Of halls one under another a map charts the one its holder is in, and
    /// of the rest what is a short walk off and no more, however near they lie
    /// through the rock.
    #[test]
    fn halls_one_under_another_are_charted_one_at_a_time() {
        // Two floors, and a slope from the one down to the other a long walk off
        let map = hollowed(2, |q, r| match (q, r) {
            (0..=20, -4..=4) => vec![-10, -20],
            (21..=29, 0) => vec![-10 - (q - 20)],
            (30, 0) => vec![-20],
            _ => Vec::new(),
        });
        let mut charts = Charts::default();
        charts.chart(1, &map, &BARE, Qrz { q: 4, r: 0, z: -9 });
        let levels = |charts: &Charts| floors(charts, 1).iter().map(|floor| floor.z).collect::<HashSet<_>>();
        assert_eq!(levels(&charts), HashSet::from([-10]), "the hall under it is not charted with it");
        charts.chart(1, &map, &BARE, Qrz { q: 4, r: 0, z: -19 });
        assert_eq!(levels(&charts), HashSet::from([-10, -20]));
    }

    /// On the world's own ground a map carried into a cavern by the way in
    /// gives a way back down there from the open, by the world's ways, and one
    /// carried past its mouth does not.
    #[test]
    fn a_real_cavern_is_come_to_by_the_map_that_was_carried_in() {
        let islands = Islands::new(world::WORLD_SEED, default(), default());
        let made = |tile: Qrz| islands.made(tile);
        let mut walked = 0;
        for cell in islands.cells_about(0, 0, 1).into_iter().take(4) {
            let Some(cloud) = islands.cloud(cell) else { continue };
            let rooms = cloud.points.iter().filter(|p| p.kind == world::island::Kind::Landing).map(|p| (cloud.tile_at(p.x, p.y), p.z)).filter_map(|((q, r), z)| islands.under_at(q, r).into_iter().map(|(floor, _)| Qrz { q, r, z: floor.ground.z }).find(|floor| (floor.z as f64 - z).abs() <= 1.0));
            for room in rooms.take(2).collect::<Vec<_>>() {
                let map = Map::new(qrz::Map::new(common::grid::HEX_RADIUS, common::grid::RISE));
                for chunk in calculate_visible_chunks(loc_to_chunk(room), 6) {
                    crate::systems::actor::merge_and_pack(&crate::systems::actor::generate_chunk(chunk, &islands), &map, &Default::default());
                }
                // The shortest way out to the sky, from the room
                let mut came: HashMap<Qrz, Qrz> = HashMap::from([(room, room)]);
                let mut open = VecDeque::from([room]);
                let out = loop {
                    let Some(at) = open.pop_front() else { break None };
                    if map.open(at) {
                        break Some(at);
                    }
                    for (beside, _) in map.neighbors(at) {
                        if !is_full(&map, beside) && !came.contains_key(&beside) {
                            came.insert(beside, at);
                            open.push_back(beside);
                        }
                    }
                };
                let Some(out) = out else { continue };
                let way: Vec<Qrz> = std::iter::successors(Some(out), |at| came.get(at).copied().filter(|next| next != at)).collect();
                if way.len() <= 2 * WALKED as usize {
                    continue;
                }
                let mut charts = Charts::default();
                charts.chart(1, &map, &made, out + Qrz::Z);
                assert_eq!(charts.map(1).unwrap().way(out, room), None, "from its mouth the way down to {room:?} is not known");
                for at in &way {
                    charts.chart(1, &map, &made, *at + Qrz::Z);
                }
                let legs = charts.map(1).unwrap().way(out, room).expect("walked, it is");
                assert!(legs.iter().all(|&leg| charts.lies().open(leg)));
                let crossed: Vec<_> = legs.iter().filter(|leg| leg.by != leg.to && !map.open(leg.by)).collect();
                assert!(crossed.iter().filter(|leg| made(leg.by).road).count() * 2 >= crossed.len(), "it goes by the world's ways: {crossed:?}");
                walked += 1;
            }
        }
        assert!(walked > 0, "some cavern is a walk from the open");
    }

    /// The ground as it lies, kept from an earlier run, is read again the
    /// first time a run charts it.
    #[test]
    fn ground_kept_is_read_again() {
        let chunk = ChunkId(0, 0);
        let mut charts = Charts::default();
        charts.recall(LIES, Leaf::of(chunk, vec![(7, false); common_bevy::chunk::CHUNK_TILES], Vec::new()).unwrap());
        charts.chart(1, &ground(0), &BARE, on(chunk));
        assert_eq!((charts.lies().ground((0, 0)), charts.map(1).unwrap().ground((0, 0))), (Some(Qrz::default()), Some(Qrz::default())));
        assert!(charts.take_changed().0.contains(&(LIES, chunk)));
    }

    /// A chunk no map was charted from is not read as the ground changes.
    #[test]
    fn only_charted_ground_is_kept_up() {
        let map = ground(0);
        let mut charts = Charts::default();
        charts.relay(&map, &BARE, ChunkId(0, 0));
        assert!(charts.lies().is_empty());
    }
}
