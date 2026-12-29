//! Herds: animals that wander an island from landing to landing.
//!
//! An island has a few ([`Herd`]), each with a home landing, whose ground
//! says its kind, and the landings about it no walk between which takes
//! more than [`WALKED`] of a stretch. What a herd is and where it is bound is
//! drawn from its island's own seed, so it is the same herd after a restart.
//!
//! The calendar says where one is. Its daytime is parted into stretches of
//! [`Setting::HerdStretch`], and in each a herd has a landing no other has
//! ([`Country::bound`]): it sets out as the stretch begins, comes there
//! before it ends and grazes until the next. While no player is near nothing
//! of it is in the world: its place is worked out from the time
//! ([`Country::place`]). As one comes near it is brought out there, an
//! engagement like a den's group, and from then its place walks: a tile at a
//! time toward the landing the calendar gives, from wherever it stands, its
//! animals strolling about it (`combat::behaviour::chase::Chase::roams`). It
//! stands while any of them fights and waits for them where they fall
//! behind. Left unwatched it goes as any engagement does, and where that was
//! is held till the stretch is out ([`Left`]): it goes on from there, and
//! grazes the less.
//!
//! A route is found on a chart of the island laid for a body that jumps
//! ([`Climb::JUMP`]), with the sea and quiet ground (`Hubs::quiet`) shut to
//! it, so no herd wanders to a hub. The chart is read from the world's
//! generator with what players changed laid over it, off the main thread:
//! an island is wider than the ground a server holds about a player at its
//! shore. It is read again as its ground changes and as each stretch begins.
//!
//! Only the dead are kept ([`Losses`]): a herd is whole again
//! [`Setting::HerdReturn`] after it last lost an animal, once no player is
//! near its place.

use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    sync::Arc,
    time::Duration,
};

use bevy::{
    prelude::*,
    tasks::{block_on, futures_lite::future::poll_once, AsyncComputeTaskPool, Task},
};
use combat::{behaviour::chase::STROLL, engagement::{spawn_engagement, spawn_member, Engagement}};
use common_bevy::{
    animal::Animal,
    chart::{Chart, Leaf, Leg},
    chunk::{calculate_visible_chunks, chunk_tiles, loc_to_chunk, ChunkId, CHUNK_SPACING},
    components::{behaviour::Side, entity_type::actor::ActorIdentity, status::Status, target::Target, Loc},
    hubs::Hubs,
    message::{Do, Event},
    moment::Moment,
    resources::map::Map,
    settings::{Setting, Settings},
    systems::{movement::{Climb, COVER_FULL, MOVEMENT_SPEED}, When},
    tuning::Tuning,
};
use qrz::Qrz;
use serde::{Deserialize, Serialize};

use crate::{
    resources::{islands::Islands, Lobby},
    systems::{
        dens::{sited, EngagementEnded, NOTICE, PLACE_RANGE},
        gathering::{TileChanged, WorldChanges},
    },
};

type Tile = (i32, i32);

/// The fewest and the most herds an island has.
const HERDS: (u8, u8) = (2, 4);

/// One herd in so many is pumas'.
const PUMAS: u64 = 4;

/// How often herds are tended.
const TEND: Duration = Duration::from_millis(250);

/// How long after its ground first changes a country is read again: a hub
/// going up changes it many times a minute. And how long after a herd comes
/// to where its route is shut.
const CHANGED: Duration = Duration::from_secs(60);
const SHUT: Duration = Duration::from_secs(1);

/// The most of a stretch a walk between two of a herd's landings takes: the
/// rest is for grazing, and makes up what a herd is held up.
const WALKED: f32 = 2.0 / 3.0;

/// The share of a stroll's pace a herd's place goes at, so its animals keep
/// up with it.
const PLACE_PACE: f32 = 0.9;

/// How far a herd's nearest animal may be from its place before that waits,
/// in tiles.
const BEHIND: i32 = 2 * STROLL as i32;

/// A number drawn from an island's `seed` for `what` of its `nth` herd:
/// SplitMix64, the same on every build, since what a herd lost is kept by
/// which one it is.
fn draw(seed: u64, nth: u8, what: u64) -> u64 {
    let mut x = seed ^ (nth as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (what + 1).wrapping_mul(0xd1b5_4a32_d192_ed03);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

/// What is drawn, each its own `what` of [`draw`]: three of a herd, and past
/// them the order of an island's landings in each stretch.
mod drawn {
    pub const PUMA: u64 = 0;
    pub const SIZE: u64 = 1;
    pub const HOME: u64 = 2;
    pub const BOUND: u64 = 16;
}

/// One herd of an island.
#[derive(Clone, Debug, PartialEq)]
pub struct Herd {
    pub nth: u8,
    pub animal: Animal,
    /// How many it is whole
    pub size: u8,
    /// The landings it wanders among, its home first
    pub landings: Vec<Tile>,
    seed: u64,
}

impl Herd {
    /// Its landings in the order the stretch `stretch` puts them in, the
    /// one it would soonest go to first.
    fn order(&self, stretch: u64) -> Vec<Tile> {
        let mut landings = self.landings.clone();
        landings.sort_unstable_by_key(|&(q, r)| draw(self.seed ^ (q as u32 as u64) << 32 ^ r as u32 as u64, 0, drawn::BOUND + stretch));
        landings
    }
}

/// Gives each of `herds` a landing of its own in the stretch `stretch`,
/// past those `taken`: the first in its order that leaves one for each herd
/// after it. False where there is no such sharing.
fn share(herds: &[Herd], stretch: u64, taken: &mut Vec<Tile>) -> bool {
    let Some((herd, rest)) = herds.split_first() else { return true };
    for landing in herd.order(stretch) {
        if taken.contains(&landing) {
            continue;
        }
        taken.push(landing);
        if share(rest, stretch, taken) {
            return true;
        }
        taken.pop();
    }
    false
}

/// Where a herd that was in the world was as it left it: the stretch, how
/// much of it had gone, and the tile.
type Left = (u64, Duration, Tile);

/// What a herd does in a stretch: it sets out from `from` once `began` of
/// it has gone, and goes by `way` to the landing it is bound for. One with
/// no way there stays.
struct Journey {
    from: Tile,
    began: Duration,
    way: Option<Vec<Leg>>,
    bound: Tile,
}

/// An island's ground as its herds go over it, and the herds.
pub struct Country {
    chart: Chart,
    herds: Vec<Herd>,
    /// The journey of each herd in the stretch last asked after
    journeys: Option<(u64, Vec<Journey>)>,
    /// The stretch it was read in, and when it is to be read again, where
    /// its ground has changed since
    read: u64,
    again: Option<Moment>,
}

impl Country {
    /// Has it read again by `by`, or when it was to be if that is sooner.
    fn read_by(&mut self, by: Moment) {
        self.again = Some(self.again.map_or(by, |again| again.min(by)));
    }
}

/// The daytime there has been by `when`, in stretches of `stretch`: which
/// this is, and how much of it has gone. By night none goes.
fn stretch_at(when: When, stretch: Duration) -> (u64, Duration) {
    let day = when.daytime_since(When(0));
    ((day.as_millis() / stretch.as_millis()) as u64, Duration::from_millis((day.as_millis() % stretch.as_millis()) as u64))
}

/// How many tiles a second a herd's place goes.
fn pace(settings: &Settings) -> f32 {
    MOVEMENT_SPEED * 1000.0 * settings.share(Setting::BurdenedPace) * PLACE_PACE / (common::grid::HEX_RADIUS * 3f32.sqrt())
}

/// The tile `steps` steps along `way` over `chart`, its end where it is no
/// longer.
fn along(chart: &Chart, way: &[Leg], mut steps: u32) -> Option<Tile> {
    for leg in way {
        if steps < leg.steps {
            return chart.walk(*leg).get(steps as usize).map(|tile| (tile.q, tile.r));
        }
        steps -= leg.steps;
    }
    way.last().map(|leg| (leg.to.q, leg.to.r))
}

/// The way over `chart` from the open ground of `from` to that of `to`.
fn way(chart: &Chart, from: Tile, to: Tile) -> Option<Vec<Leg>> {
    chart.way(chart.ground(from)?, chart.ground(to)?)
}

/// The open ground of `tile`, or that of the first tile beside it, a herd can
/// stand on.
fn standing(chart: &Chart, tile: Tile) -> Option<Tile> {
    chart.beside(chart.ground(tile)?).map(|tile| (tile.q, tile.r))
}

impl Country {
    /// The country of the island of `cloud`, each tile as `ground` says: its
    /// level and whether it is full, or shut to a herd. Its home's ground
    /// says a herd's kind as `habitat` reads it. No walk between two of a
    /// herd's landings is over `most` steps, and a den's landing is no herd's.
    pub fn read(cloud: &world::island::Cloud, stretch: u64, most: u32, ground: impl Fn(i32, i32) -> (i32, bool), habitat: impl Fn(i32, i32) -> common::den::Habitat) -> Self {
        let mut chart = Chart::default();
        for chunk in chunks(cloud) {
            let tiles = chunk_tiles(chunk).map(|(q, r)| ground(q, r)).collect();
            chart.lay(Arc::new(Leaf::climbed(chunk, tiles, Vec::new(), Climb::JUMP).expect("a chunk's tiles")));
        }
        let dens = sited(cloud);
        let mut seen = HashSet::new();
        let open: Vec<(Tile, Option<Tile>)> =
            cloud.landings().map(|(tile, _)| tile).filter(|tile| !dens.contains(tile)).map(|tile| (tile, standing(&chart, tile).filter(|&beside| seen.insert(beside)))).collect();
        // How many steps a walk takes, where it is not too many: each found once
        let mut walks: HashMap<(Tile, Tile), Option<u32>> = HashMap::new();
        let mut walk = |a: Tile, b: Tile| {
            let steps = walks.entry((a.min(b), a.max(b))).or_insert_with_key(|&(a, b)| Some(way(&chart, a, b)?.iter().map(|leg| leg.steps).sum()));
            steps.filter(|&steps| steps <= most)
        };
        let many = HERDS.0 + (draw(cloud.seed, u8::MAX, 0) % (HERDS.1 - HERDS.0 + 1) as u64) as u8;
        let mut taken = HashSet::new();
        let mut herds: Vec<Herd> = Vec::new();
        for nth in 0..many {
            // Which landing is whose never turns on which are shut
            let first = draw(cloud.seed, nth, drawn::HOME) as usize % open.len().max(1);
            let Some(own) = (0..open.len()).map(|k| (first + k) % open.len()).find(|k| taken.insert(*k)) else { break };
            let (landing, Some(home)) = open[own] else { continue };
            let animal = match draw(cloud.seed, nth, drawn::PUMA) % PUMAS {
                0 => Animal::Puma,
                _ => Animal::grazing_on(habitat(landing.0, landing.1)),
            };
            let (few, most) = animal.together();
            let mut near: Vec<(u32, Tile)> = open.iter().filter_map(|(_, tile)| *tile).filter(|&tile| tile != home).filter_map(|tile| Some((walk(home, tile)?, tile))).collect();
            near.sort_unstable();
            let mut landings = vec![home];
            for (_, tile) in near {
                if landings.iter().all(|&other| walk(other, tile).is_some()) {
                    landings.push(tile);
                }
            }
            herds.push(Herd {
                nth,
                animal,
                size: few + (draw(cloud.seed, nth, drawn::SIZE) % (most - few + 1) as u64) as u8,
                landings,
                seed: cloud.seed,
            });
        }
        Self { chart, herds, journeys: None, read: stretch, again: None }
    }

    /// The landing each herd is bound for in the stretch `stretch`, no two
    /// the same one.
    fn bound(&self, stretch: u64) -> Vec<Tile> {
        let mut bound = Vec::new();
        // No two are at home on one landing, so there is always a sharing
        assert!(share(&self.herds, stretch, &mut bound), "each at home is one");
        bound
    }

    /// What each herd does in the stretch `stretch`: from the landing it was
    /// bound for before, or from where `left` says that herd was left in it.
    fn journeys(&mut self, stretch: u64, left: impl Fn(u8) -> Option<Left>) -> &[Journey] {
        if self.journeys.as_ref().is_none_or(|&(of, _)| of != stretch) {
            let landings = std::iter::zip(self.bound(stretch.saturating_sub(1)), self.bound(stretch));
            let journeys = std::iter::zip(&self.herds, landings).map(|(herd, (last, bound))| {
                let left = left(herd.nth).filter(|&(of, ..)| of == stretch).and_then(|(_, gone, at)| Some((standing(&self.chart, at)?, gone)));
                let (from, began) = left.unwrap_or((last, Duration::ZERO));
                Journey { from, began, way: way(&self.chart, from, bound), bound }
            });
            self.journeys = Some((stretch, journeys.collect()));
        }
        &self.journeys.as_ref().expect("just found").1
    }

    /// Where the herd `herd` is, `gone` into the stretch whose journeys were
    /// last asked after, going `pace` tiles a second.
    fn place(&self, herd: usize, gone: Duration, pace: f32) -> Tile {
        let journey = &self.journeys.as_ref().expect("a journey is asked after first").1[herd];
        let steps = (gone.saturating_sub(journey.began).as_secs_f32() * pace) as u32;
        journey.way.as_ref().map_or(journey.from, |way| along(&self.chart, way, steps).unwrap_or(journey.bound))
    }

    /// The tiles from `from` to `to`, `from` left out; none where nothing
    /// joins them.
    fn route(&self, from: Tile, to: Tile) -> Option<VecDeque<Tile>> {
        Some(way(&self.chart, from, to)?.into_iter().flat_map(|leg| self.chart.walk(leg).into_iter().skip(1)).map(|tile| (tile.q, tile.r)).collect())
    }
}

/// How far from its seat an island's shore runs, in tiles.
fn shore(cloud: &world::island::Cloud) -> i32 {
    cloud.shore.iter().map(|&(x, y)| qrz::hex_distance(cloud.tile_at(x, y), cloud.centre)).max().unwrap_or(0)
}

/// The chunks an island's chart is of: every one its land lies on.
fn chunks(cloud: &world::island::Cloud) -> impl Iterator<Item = ChunkId> {
    calculate_visible_chunks(loc_to_chunk(Qrz { q: cloud.centre.0, r: cloud.centre.1, z: 0 }), (shore(cloud) / CHUNK_SPACING) as u8 + 1).into_iter()
}

/// What an island's herds have lost, by which of them each is: how many,
/// and when the last.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Losses(BTreeMap<u8, (u8, When)>);

/// A herd in the world: its engagement and animals, where its place is, the
/// way still ahead of that and the landing it leads to, and how long it has
/// been on the step to the next tile.
struct Out {
    engagement: Entity,
    animals: Vec<Entity>,
    at: Tile,
    way: VecDeque<Tile>,
    bound: Option<Tile>,
    spent: Duration,
}

/// Every island near a player as its herds go over it, the herds out in the
/// world, and what any has lost.
#[derive(Resource, Default)]
pub struct Herds {
    countries: HashMap<Tile, Country>,
    /// The country being read, one at a time
    reading: Option<(Tile, Task<Country>)>,
    out: HashMap<(Tile, u8), Out>,
    /// Where each herd that was out in this stretch was left
    left: HashMap<(Tile, u8), Left>,
    lost: HashMap<Tile, Losses>,
    changed: HashSet<Tile>,
}

impl Herds {
    /// Sets what the herds of the island `cell` had lost in an earlier run.
    pub fn recall(&mut self, cell: Tile, losses: Losses) {
        self.lost.insert(cell, losses);
    }

    /// The islands whose herds lost an animal or came whole since the last
    /// call.
    pub fn take_changed(&mut self) -> Vec<Tile> {
        self.changed.drain().collect()
    }

    /// What the herds of the island `cell` have lost; none where every one
    /// is whole.
    pub fn losses(&self, cell: Tile) -> Option<&Losses> {
        self.lost.get(&cell)
    }

    fn dead(&self, cell: Tile, nth: u8) -> u8 {
        self.lost.get(&cell).and_then(|losses| losses.0.get(&nth)).map_or(0, |lost| lost.0)
    }

    /// Notes that `animal` died at `now`, where it was a herd's.
    fn died(&mut self, animal: Entity, now: When) {
        let Some((&(cell, nth), out)) = self.out.iter_mut().find(|(_, out)| out.animals.contains(&animal)) else { return };
        out.animals.retain(|&other| other != animal);
        let lost = self.lost.entry(cell).or_default().0.entry(nth).or_insert((0, now));
        *lost = (lost.0 + 1, now);
        self.changed.insert(cell);
    }

    /// Lets the herd `nth` of `cell` be whole again.
    fn whole(&mut self, cell: Tile, nth: u8) {
        let Some(losses) = self.lost.get_mut(&cell) else { return };
        losses.0.remove(&nth);
        if losses.0.is_empty() {
            self.lost.remove(&cell);
        }
        self.changed.insert(cell);
    }
}

/// Notes the ground of each country that players changed, so it is read
/// again.
pub fn heed_ground(mut herds: ResMut<Herds>, mut changed: MessageReader<TileChanged>, islands: Res<Islands>, time: Res<Time>) {
    let now = Moment::ZERO + time.elapsed();
    let mut cells: HashSet<Tile> = HashSet::new();
    for change in changed.read() {
        cells.extend(islands.cells_about(change.tile.q, change.tile.r, 0));
    }
    for cell in cells {
        if let Some(country) = herds.countries.get_mut(&cell) {
            country.read_by(now + CHANGED);
        }
    }
}

/// Reads the country of each island a player is near, off the main thread
/// and one at a time, once every change kept of its ground is held: anew, as
/// its ground has changed, and as each stretch begins, since quiet ground
/// spreads. Lets go of those no player is near.
pub fn read_countries(
    mut herds: ResMut<Herds>,
    mut changes: ResMut<WorldChanges>,
    islands: Res<Islands>,
    hubs: Res<Hubs>,
    lobby: Res<Lobby>,
    players: Query<&Loc>,
    time: Res<Time>,
    runtime: Res<combat::RunTime>,
    settings: Res<Settings>,
) {
    let now = Moment::ZERO + time.elapsed();
    let herds = &mut *herds;
    if let Some((cell, task)) = &mut herds.reading {
        let Some(country) = block_on(poll_once(task)) else { return };
        debug!("herds: {} on the island of {cell:?}: {:?}", country.herds.len(), country.herds.iter().map(|herd| (herd.animal, herd.size, herd.landings.len())).collect::<Vec<_>>());
        herds.countries.insert(*cell, country);
        herds.reading = None;
    }
    let near: HashSet<Tile> = lobby.right_values().filter_map(|&player| players.get(player).ok()).flat_map(|loc| islands.cells_about(loc.q, loc.r, 1)).collect();
    herds.countries.retain(|cell, _| near.contains(cell) || herds.out.keys().any(|(island, _)| island == cell));
    let (stretch, _) = stretch_at(runtime.when(&time), settings.lasts(Setting::HerdStretch));
    let due = |country: Option<&Country>| country.is_none_or(|country| country.read != stretch || country.again.is_some_and(|again| now >= again));
    let mut wanted: Vec<Tile> = near.into_iter().filter(|cell| due(herds.countries.get(cell))).collect();
    // Those not read at all before those to read again
    wanted.sort_unstable_by_key(|cell| (herds.countries.contains_key(cell), *cell));
    for cell in wanted {
        let Some(cloud) = islands.cloud(cell) else { continue };
        // Every chunk is asked after, so those not held come
        if chunks(&cloud).filter(|&chunk| !changes.holds(chunk)).count() > 0 {
            continue;
        }
        let laid = changes.about(cloud.centre, shore(&cloud) + 3 * CHUNK_SPACING);
        let (islands, hubs) = (islands.clone(), hubs.clone());
        let most = (settings.lasts(Setting::HerdStretch).as_secs_f32() * pace(&settings) * WALKED) as u32;
        herds.reading = Some((cell, AsyncComputeTaskPool::get().spawn(async move {
            let ground = |q: i32, r: i32| {
                let level = islands.elevation_at(q, r);
                let cover = laid.get(&(q, r)).copied().unwrap_or_else(|| islands.cover_at(q, r));
                (level, level < 0 || cover.fullness() >= COVER_FULL || hubs.quiet((q, r)))
            };
            Country::read(&cloud, stretch, most, ground, |q, r| islands.habitat_at(q, r))
        })));
        return;
    }
}

/// Hears every frame which animals died and which herds left the world, and
/// each [`TEND`] brings out every herd whose place a player has come near,
/// and walks the place of each that is out.
#[allow(clippy::too_many_arguments)]
pub fn tend_herds(
    mut herds: ResMut<Herds>,
    mut ended: MessageReader<EngagementEnded>,
    mut messages: MessageReader<Do>,
    lobby: Res<Lobby>,
    locs: Query<&Loc, Without<Engagement>>,
    fighting: Query<(&Target, Option<&Status>)>,
    map: Res<Map>,
    tuning: Res<Tuning>,
    time: Res<Time>,
    runtime: Res<combat::RunTime>,
    settings: Res<Settings>,
    hubs: Res<Hubs>,
    mut last: Local<Moment>,
    mut commands: Commands,
) {
    let (now, when) = (Moment::ZERO + time.elapsed(), runtime.when(&time));
    let herds = &mut *herds;
    for message in messages.read() {
        if let Do { event: Event::Despawn { ent, died: true } } = message {
            herds.died(*ent, when);
        }
    }
    let at = stretch_at(when, settings.lasts(Setting::HerdStretch));
    let pace = pace(&settings);
    for ending in ended.read() {
        let Some((key, out)) = herds.out.extract_if(|_, out| out.engagement == ending.engagement).next() else { continue };
        herds.left.insert(key, (at.0, at.1, out.at));
        if let Some(country) = herds.countries.get_mut(&key.0) {
            country.journeys = None;
        }
    }
    let since = now.since(*last);
    if since < TEND {
        return;
    }
    *last = now;

    let players: Vec<Loc> = lobby.right_values().filter_map(|&player| locs.get(player).ok()).copied().collect();
    let near = |(q, r): Tile| players.iter().any(|player| player.flat_distance(&Qrz { q, r, z: 0 }) <= PLACE_RANGE);
    herds.left.retain(|_, (stretch, ..)| *stretch == at.0);

    let cells: Vec<Tile> = herds.countries.keys().copied().collect();
    for cell in cells {
        let many = herds.countries[&cell].herds.len();
        for k in 0..many {
            let country = herds.countries.get_mut(&cell).expect("it is one of those held");
            let herd = country.herds[k].clone();
            let bound = country.journeys(at.0, |nth| herds.left.get(&(cell, nth)).copied())[k].bound;
            let key = (cell, herd.nth);
            if let Some(out) = herds.out.get_mut(&key) {
                walk(out, country, bound, when.is_night(), since, pace, now, &map, &locs, &fighting, &mut commands);
                continue;
            }
            let place = country.place(k, at.1, pace);
            let watched = near(place);
            let lost = herds.lost.get(&cell).and_then(|losses| losses.0.get(&herd.nth)).copied();
            if let Some((_, since)) = lost.filter(|_| !watched) {
                if when >= since + settings.lasts(Setting::HerdReturn) {
                    herds.whole(cell, herd.nth);
                }
                continue;
            }
            let living = herd.size.saturating_sub(herds.dead(cell, herd.nth));
            if !watched || living == 0 {
                continue;
            }
            let Some((floor, _)) = map.get_by_qr(place.0, place.1) else { continue };
            let level = hubs.level(place).saturating_sub(herd.animal.below()).max(1);
            let elevation = |q: i32, r: i32| map.get_by_qr(q, r).map_or(floor.z, |(floor, _)| floor.z);
            let kind = ActorIdentity::Animal(herd.animal);
            let engagement = spawn_engagement(&tuning, floor + Qrz::Z, kind, Side::WILD, level, NOTICE, 0, elevation, &mut commands, &time);
            let animals = (0..living as usize).map(|i| spawn_member(&tuning, engagement, floor + Qrz::Z, i, kind, Side::WILD, level, NOTICE, elevation, &mut commands, &time)).collect();
            info!("herd: {living} {} at level {level} at {place:?}, bound for {bound:?}", herd.animal.name());
            herds.out.insert(key, Out { engagement, animals, at: place, way: VecDeque::new(), bound: None, spent: Duration::ZERO });
        }
    }
}

/// Walks the place of a herd in the world on through `since` toward the
/// landing it is `bound` for: not by night, nor while one of its animals
/// fights or none is by it, nor onto ground not built yet. Where the ground
/// no longer gives its next step its country is to be read again, and it
/// goes on from there by that.
#[allow(clippy::too_many_arguments)]
fn walk(out: &mut Out, country: &mut Country, bound: Tile, night: bool, since: Duration, pace: f32, now: Moment, map: &Map, locs: &Query<&Loc, Without<Engagement>>, fighting: &Query<(&Target, Option<&Status>)>, commands: &mut Commands) {
    let busy = |animal: &Entity| fighting.get(*animal).is_ok_and(|(target, status)| target.entity.is_some() || status.is_some_and(|status| status.returning));
    let at = Qrz { q: out.at.0, r: out.at.1, z: 0 };
    let beside = out.animals.iter().filter_map(|animal| locs.get(*animal).ok()).any(|loc| loc.flat_distance(&at) <= BEHIND);
    if night || !beside || out.animals.iter().any(busy) {
        return;
    }
    if out.bound != Some(bound) {
        // Off the route its chart gives, it waits for one read anew
        let Some(from) = standing(&country.chart, out.at) else { return };
        (out.bound, out.way, out.spent) = (Some(bound), country.route(from, bound).unwrap_or_default(), Duration::ZERO);
    }
    out.spent += since;
    let step = Duration::from_secs_f32(1.0 / pace);
    while out.spent >= step {
        out.spent -= step;
        let Some(&next) = out.way.front() else {
            out.spent = Duration::ZERO;
            return;
        };
        let Some(((from, _), (onto, _))) = map.get_by_qr(out.at.0, out.at.1).zip(map.get_by_qr(next.0, next.1)) else {
            out.spent = Duration::ZERO;
            return;
        };
        if !Climb::JUMP.takes(map, from, onto) {
            out.bound = None;
            country.read_by(now + SHUT);
            return;
        }
        out.way.pop_front();
        out.at = next;
        commands.entity(out.engagement).try_insert(Loc::new(onto + Qrz::Z));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An hour of the game's day, which is four of the clock's.
    const HOUR: u64 = 4 * 3_600_000 / 24;

    /// The `nth` herd of an island of three landings.
    fn herd(nth: u8) -> Herd {
        Herd { nth, animal: Animal::Goat, size: 3, landings: vec![(0, 0), (40, 0), (0, 40)], seed: 77 }
    }

    /// Open flat ground some chunks round the origin.
    fn plain(reach: u8) -> Chart {
        let mut chart = Chart::default();
        for chunk in calculate_visible_chunks(ChunkId(0, 0), reach) {
            chart.lay(Arc::new(Leaf::climbed(chunk, vec![(5, false); common_bevy::chunk::CHUNK_TILES], Vec::new(), Climb::JUMP).unwrap()));
        }
        chart
    }

    fn country(herds: Vec<Herd>) -> Country {
        Country { chart: plain(4), herds, journeys: None, read: 0, again: None }
    }

    /// A stretch is the day's: by night none passes, and by morning the next
    /// has only begun.
    #[test]
    fn no_time_goes_for_a_herd_by_night() {
        let stretch = Duration::from_secs(600);
        let day = 24 * HOUR;
        let at = |hour: u64| stretch_at(When(day * 700 + hour * HOUR), stretch);
        assert_eq!(at(22), at(23));
        assert_eq!(stretch_at(When(day * 700 + 22 * HOUR), stretch), stretch_at(When(day * 701 + 6 * HOUR), stretch), "dusk and dawn");
        assert!(at(8).0 > at(7).0, "and by day it does");
    }

    /// The landings a herd is bound for are the same however often they are
    /// asked and every one is come to, and two herds of an island are never
    /// bound for one at once.
    #[test]
    fn a_herd_goes_to_every_landing_it_has_and_its_own_way() {
        let country = country(vec![herd(0), herd(1), Herd { landings: vec![(40, 0)], ..herd(2) }]);
        let bound: Vec<Vec<Tile>> = (0..60).map(|stretch| country.bound(stretch)).collect();
        assert_eq!(bound, (0..60).map(|stretch| country.bound(stretch)).collect::<Vec<_>>());
        assert!(bound.iter().all(|bound| bound[0] != bound[1] && bound[2] == (40, 0) && !bound[..2].contains(&bound[2])), "one with nowhere else to go has its home");
        assert!([(0, 0), (0, 40)].iter().all(|landing| bound.iter().any(|bound| bound[0] == *landing)));
    }

    /// Unwatched, a herd is along its route from the last landing as far as
    /// the time has brought it, never two steps on in the time of one, and at
    /// its landing from when it comes there.
    #[test]
    fn unwatched_it_goes_along_its_route_and_grazes_at_its_end() {
        let mut country = country(vec![herd(0)]);
        let stretch = (1..).find(|&stretch| country.bound(stretch - 1) != country.bound(stretch)).unwrap();
        let (from, to) = (country.bound(stretch - 1)[0], country.bound(stretch)[0]);
        assert_eq!(country.journeys(stretch, |_| None)[0].bound, to);
        let steps: Vec<Tile> = (0..200).map(|secs| country.place(0, Duration::from_secs(secs), 1.0)).collect();
        assert_eq!(steps[0], from);
        assert!(steps.windows(2).all(|pair| qrz::hex_distance(pair[0], pair[1]) <= 1), "a step at a time");
        assert_eq!(steps[199], to);
        let left = steps.iter().position(|&at| at == to).unwrap() as i32;
        assert!(left >= qrz::hex_distance(from, to), "no sooner than its steps take it");
    }

    /// Left anywhere, on its way or off it, a herd goes on from that very
    /// tile a step at a time and comes to its landing yet; in the next stretch
    /// it sets out from there.
    #[test]
    fn left_by_a_player_it_goes_on_from_where_it_stands() {
        let mut country = country(vec![herd(0)]);
        let stretch = (1..).find(|&stretch| country.bound(stretch - 1) != country.bound(stretch)).unwrap();
        let to = country.bound(stretch)[0];
        let left = |_: u8| Some((stretch, Duration::from_secs(60), (22, 9)));
        country.journeys(stretch, left);
        let steps: Vec<Tile> = (60..260).map(|secs| country.place(0, Duration::from_secs(secs), 1.0)).collect();
        assert_eq!((steps[0], steps[199]), ((22, 9), to));
        assert!(steps.windows(2).all(|pair| qrz::hex_distance(pair[0], pair[1]) <= 1), "it never skips");
        country.journeys(stretch + 1, left);
        assert_eq!(country.place(0, Duration::ZERO, 1.0), to);
    }

    /// The dead are kept by island and herd until the herd is whole, and the
    /// store is told of each change.
    #[test]
    fn what_a_herd_lost_is_told_until_it_is_whole() {
        let mut herds = Herds::default();
        let animals: Vec<Entity> = (1..=3).map(|n| Entity::from_raw_u32(n).unwrap()).collect();
        let out = |animals: Vec<Entity>| Out { engagement: Entity::from_raw_u32(9).unwrap(), animals, at: (0, 0), way: VecDeque::new(), bound: None, spent: Duration::ZERO };
        herds.out.insert(((4, 5), 1), out(animals.clone()));
        herds.died(animals[0], When(10));
        herds.died(animals[0], When(11));
        herds.died(Entity::from_raw_u32(50).unwrap(), When(12));
        herds.died(animals[2], When(20));
        assert_eq!((herds.dead((4, 5), 1), herds.dead((4, 5), 0)), (2, 0));
        assert_eq!(herds.take_changed(), vec![(4, 5)]);
        let kept = serde_json::to_value(herds.losses((4, 5)).unwrap()).unwrap();
        assert_eq!(kept, serde_json::json!({"1": [2, 20]}));
        let mut after = Herds::default();
        after.recall((4, 5), serde_json::from_value(kept).unwrap());
        assert_eq!(after.dead((4, 5), 1), 2);
        after.whole((4, 5), 1);
        assert!(after.losses((4, 5)).is_none() && after.take_changed() == vec![(4, 5)]);
    }

    /// The herds of real islands: each has its kind and its landings, none a
    /// den's, each a walk that fits a stretch from every other, and joined to
    /// its home there and back over ground none of which is sea, full or
    /// shut; reading the island again gives the same.
    #[test]
    fn a_real_islands_herds_have_somewhere_to_go() {
        const MOST: u32 = 500;
        let islands = Islands::new(world::WORLD_SEED, default(), default());
        let read = |cloud: &world::island::Cloud| {
            let ground = |q: i32, r: i32| (islands.elevation_at(q, r), islands.elevation_at(q, r) < 0 || islands.cover_at(q, r).fullness() >= COVER_FULL);
            Country::read(cloud, 3, MOST, ground, |q, r| islands.habitat_at(q, r))
        };
        let cells = islands.cells_about(0, 0, 1);
        let mut roam = 0;
        for cell in cells.iter().take(2) {
            let cloud = islands.cloud(*cell).unwrap();
            let began = std::time::Instant::now();
            let country = read(&cloud);
            println!("island {cell:?} in {:.2?}: {:?}", began.elapsed(), country.herds.iter().map(|herd| (herd.animal, herd.size, herd.landings.len())).collect::<Vec<_>>());
            assert_eq!(read(&cloud).herds, country.herds);
            let dens = sited(&cloud);
            for stretch in 0..20 {
                let bound: HashSet<Tile> = country.bound(stretch).into_iter().collect();
                assert_eq!(bound.len(), country.herds.len(), "no two bound for one landing");
            }
            for herd in &country.herds {
                let (few, most) = herd.animal.together();
                assert!((few..=most).contains(&herd.size));
                assert!(herd.landings.iter().all(|landing| !dens.contains(landing)));
                roam += (herd.landings.len() > 1) as u32;
                for from in &herd.landings {
                    let far = herd.landings.iter().map(|to| country.route(*from, *to).expect("a route joins them").len()).max().unwrap();
                    assert!(far as f32 <= MOST as f32 / WALKED, "it comes to any from any other within a stretch, and that took {far}");
                }
                for &landing in &herd.landings {
                    let there = country.route(herd.landings[0], landing).expect("a route joins them");
                    assert!(country.route(landing, herd.landings[0]).is_some(), "and one back");
                    let mut at = herd.landings[0];
                    for step in there {
                        let (from, onto) = (country.chart.ground(at).unwrap(), country.chart.ground(step).unwrap());
                        assert!(from.flat_distance(&onto) == 1 && country.chart.node(onto).is_some() && onto.z >= 0 && from.z.abs_diff(onto.z) <= common::grid::JUMP);
                        at = step;
                    }
                    assert_eq!(at, landing);
                }
            }
        }
        assert!(roam > 0, "some herd has another landing to go to");
    }

    /// Animals following their place over real ground, its corners bent
    /// where its cliffs go by, come down from an edge no further than a step
    /// of their route goes.
    #[test]
    fn a_real_herd_never_walks_off_a_cliff() {
        use bevy::ecs::system::RunSystemOnce;
        use combat::{behaviour::chase::{chase, Chase}, dice::{Dice, Rolls}, engagement::EngagementMember};
        use common_bevy::components::{heading::Heading, position::Position, ActorAttributes, AirTime, AttackRange, Turn};

        const TILES: usize = 90;
        let islands = Islands::new(world::WORLD_SEED, default(), default());
        let cloud = islands.cloud(islands.cells_about(0, 0, 1)[0]).unwrap();
        let ground = |q: i32, r: i32| (islands.elevation_at(q, r), islands.elevation_at(q, r) < 0 || islands.cover_at(q, r).fullness() >= COVER_FULL);
        let country = Country::read(&cloud, 3, 500, ground, |q, r| islands.habitat_at(q, r));
        let pairs = country.herds.iter().flat_map(|herd| herd.landings.windows(2).take(3));
        let ways: Vec<Vec<Tile>> = pairs.map(|pair| country.route(pair[0], pair[1]).expect("a route joins them").into_iter().take(TILES).collect()).collect();
        assert!(!ways.is_empty(), "some herd has another landing to go to");
        std::thread::scope(|scope| for way in &ways {
            let islands = &islands;
            scope.spawn(move || {
                let map = Map::new(qrz::Map::new(common::grid::HEX_RADIUS, common::grid::RISE));
                let about: HashSet<ChunkId> = way.iter().flat_map(|&(q, r)| calculate_visible_chunks(loc_to_chunk(Qrz { q, r, z: 0 }), 1)).collect();
                for chunk in about {
                    crate::systems::actor::merge_and_pack(&crate::systems::actor::generate_chunk(chunk, islands), &map, &WorldChanges::default());
                }
                let stand = |(q, r): Tile| Loc::new(map.get_by_qr(q, r).unwrap().0 + Qrz::Z);
                let mut app = App::new();
                app.add_plugins(common_bevy::plugins::nntree::NNTreePlugin).add_message::<Do>().init_resource::<Time>();
                app.insert_resource(Dice::seeded(1)).init_resource::<Tuning>().init_resource::<Settings>();
                app.register_required_components::<Chase, Rolls>();
                app.insert_resource(map.clone());
                let place = app.world_mut().spawn(stand(way[0])).id();
                let typ = {
                    use common_bevy::components::entity_type::{actor::{ActorImpl, Approach, Origin, Resilience}, EntityType};
                    EntityType::Actor(ActorImpl::new(Origin::Evolved, Approach::Direct, Resilience::Vital, ActorIdentity::Animal(Animal::Pig)))
                };
                let animals: Vec<Entity> = way.iter().take(5).map(|&tile| {
                    let chases = Chase { acquisition_range: 10, leash_distance: 60, roams: true };
                    let body = (Position::at_tile(*stand(tile)), Heading::default(), Turn::default(), AirTime::default(), Status::default(), ActorAttributes::default());
                    app.world_mut().spawn((typ, stand(tile), Side::WILD, chases, AttackRange(2), Target::default(), EngagementMember(place), body)).id()
                }).collect();
                let level = |app: &App, animal: Entity| {
                    let at = app.world().get::<Loc>(animal).unwrap();
                    app.world().get::<AirTime>(animal).unwrap().state.grounded().then(|| map.stood(**at).unwrap())
                };
                let mut stood: Vec<Qrz> = animals.iter().map(|&animal| level(&app, animal).unwrap()).collect();
                for &tile in way {
                    app.world_mut().entity_mut(place).insert(stand(tile));
                    for _ in 0..10 {
                        app.world_mut().resource_mut::<Time>().advance_by(Duration::from_millis(125));
                        app.world_mut().run_system_once(chase).unwrap();
                        app.world_mut().run_system_once(combat::actor::update).unwrap();
                        for (&animal, stood) in animals.iter().zip(&mut stood) {
                            let Some(at) = level(&app, animal) else { continue };
                            assert!(stood.z - at.z <= Climb::JUMP.levels, "from {stood:?} down to {at:?}");
                            *stood = at;
                        }
                    }
                }
            });
        });
    }
}
