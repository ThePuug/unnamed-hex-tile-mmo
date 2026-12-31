//! Herds: creatures that wander an island from landing to landing.
//!
//! A landing takes one herd, from when that is called to it until it leaves
//! ([`Herd::landing`]); one where a nest stands, or is due to be raised
//! (`Dens::holds`), takes none. A herd grazes there for
//! [`Setting::HerdStretch`] of daylight and moves on to another. An island
//! left alone has a few ([`Country::few`]). For each killed two are called
//! ([`CALLED`]), to the free landings nearest where it fell, and set out
//! [`Setting::HerdReturn`] later: so a hunted island fills until each of its
//! landings has one, and there it holds. Where there are more than its few,
//! one that has done grazing leaves, as one short of its number does anywhere.
//! And where a broken nest is due a herd of its kind comes and raises it.
//!
//! None comes or goes in sight. A herd sets out from ground no player can see
//! ([`unseen`]), looked for as it is about to and kept nowhere, and one that
//! leaves goes to such ground.
//!
//! The herds of an island are held while a player is near it, and nothing of
//! them is kept: found again it has its few, somewhere on it. A herd's place
//! goes along its way a tile at a time whether or not anyone is by. Its
//! creatures are out in the world only while a player is near that, an
//! engagement like a den's group, strolling about it
//! (`combat::behaviour::chase::Chase::roams`), and it stands while any of them
//! fights and waits for them where they fall behind.
//!
//! A way is found on a chart of the island laid for a body that jumps
//! ([`Climb::JUMP`]), with the sea and quiet ground (`Hubs::quiet`) shut to
//! it, so no herd wanders to a hub. The chart is read from the world's
//! generator with what players changed laid over it, off the main thread:
//! an island is wider than the ground a server holds about a player at its
//! shore. It is read again as its ground changes, and every
//! [`Setting::HerdStretch`], since quiet ground spreads.

use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::Arc,
    time::Duration,
};

use bevy::{
    prelude::*,
    tasks::{block_on, futures_lite::future::poll_once, AsyncComputeTaskPool, Task},
};
use combat::{behaviour::chase::STROLL, dice::{Dice, Roll}, engagement::{roam, spawn_engagement, spawn_member, Engagement}};
use common::den::Habitat;
use common_bevy::{
    animal::Animal,
    archetype::EnemyArchetype,
    chart::{Chart, Leaf, Leg},
    chunk::{calculate_visible_chunks, chunk_tiles, loc_to_chunk, ChunkId, CHUNK_SPACING},
    components::{behaviour::Side, entity_type::actor::ActorIdentity, status::Status, target::Target, Loc},
    hubs::Hubs,
    message::{Do, Event},
    moment::Moment,
    resources::map::Map,
    settings::{Setting, Settings},
    systems::movement::{Climb, COVER_FULL, MOVEMENT_SPEED},
    tuning::Tuning,
};
use qrz::Qrz;

use crate::{
    resources::{islands::Islands, Lobby},
    systems::{
        clouds::Sent,
        dens::{sited, Dens, EngagementEnded, GROUP, NOTICE, PACK_BELOW, PLACE_RANGE},
        gathering::{TileChanged, WorldChanges},
    },
};

type Tile = (i32, i32);

/// The fewest and the most herds an island left alone has.
const HERDS: (u8, u8) = (2, 4);

/// One herd in so many is pumas'.
const PUMAS: usize = 4;

/// How many herds are called for one killed.
const CALLED: usize = 2;

/// How often herds are tended.
const TEND: Duration = Duration::from_millis(250);

/// How long after its ground first changes a country is read again: a hub
/// going up changes it many times a minute. And how long after a herd comes
/// to where its way is shut, or finds no ground out of sight, it is asked again.
const CHANGED: Duration = Duration::from_secs(60);
const SHUT: Duration = Duration::from_secs(1);

/// The share of a stroll's pace a herd's place goes at, so its creatures keep
/// up with it.
const PLACE_PACE: f32 = 0.9;

/// How far a herd's nearest creature may be from its place before that waits,
/// in tiles.
const BEHIND: i32 = 2 * STROLL as i32;

/// How near a player ground is seen whatever lies between, in tiles: it need
/// only take a few steps.
const CLEAR: i32 = 25;

/// How far from its landing a herd may set out, in tiles, and the most steps
/// it may walk there.
const FROM: i32 = 150;
const WALK: usize = 300;

/// How many tiles are looked at in one search for ground no player sees, before
/// the herd that waits on it has another begun.
const LOOKS: usize = 200;

/// How many levels over the ground a herd's creature may be seen by.
const TALL: i32 = 2;

/// How many levels over its player's feet a camera may be, back on its boom.
fn eye() -> i32 {
    (common::camera::camera_height(common::camera::MAX_GAMEPLAY_FOV) / common::grid::RISE).ceil() as i32
}

/// What wanders to a landing whose ground is of `habitat`, by two rolls: pumas
/// anywhere, now and then, and in the open wild dogs as often as what grazes
/// there.
fn wandering(habitat: Habitat, rolls: [Roll; 2]) -> ActorIdentity {
    match (habitat, rolls[0].pick(PUMAS), rolls[1].pick(2)) {
        (_, 0, _) => ActorIdentity::Animal(Animal::Puma),
        (Habitat::Open, _, 0) => ActorIdentity::Npc(EnemyArchetype::Berserker),
        _ => ActorIdentity::Animal(Animal::grazing_on(habitat)),
    }
}

/// The fewest and the most of `kind` that wander together, and how many levels
/// below the country's each is.
fn together(kind: ActorIdentity) -> ((u8, u8), u8) {
    match kind {
        ActorIdentity::Animal(animal) => (animal.together(), animal.below()),
        _ => ((2, 4), 4),
    }
}

/// A landing a herd can stand on.
#[derive(Clone, Debug, PartialEq)]
struct Landing {
    /// Its middle, by which it is known, to a den's site among others
    tile: Tile,
    /// Where a herd has its place there: its middle, or open ground beside it
    at: Tile,
    habitat: Habitat,
    /// What dens there, where it is a den's site
    dens: Option<EnemyArchetype>,
}

/// The level of each tile of an island's open ground, in one piece: a line of
/// sight asks after hundreds, which a chart keeps a chunk at a time.
struct Lie {
    /// The least of each axis it holds, and how many tiles wide it is
    from: Tile,
    wide: i32,
    levels: Vec<i16>,
}

impl Lie {
    const NONE: i16 = i16::MIN;

    fn of(tiles: &[(Tile, i32)]) -> Self {
        let span = |axis: fn(&(Tile, i32)) -> i32| (tiles.iter().map(axis).min().unwrap_or(0), tiles.iter().map(axis).max().unwrap_or(0));
        let ((q, far), (r, last)) = (span(|tile| tile.0 .0), span(|tile| tile.0 .1));
        let mut lie = Self { from: (q, r), wide: far - q + 1, levels: Vec::new() };
        lie.levels.resize((lie.wide * (last - r + 1)) as usize, Self::NONE);
        for &(tile, level) in tiles {
            let at = lie.place(tile).expect("within what all of them span");
            lie.levels[at] = level as i16;
        }
        lie
    }

    fn place(&self, (q, r): Tile) -> Option<usize> {
        let (dq, dr) = (q - self.from.0, r - self.from.1);
        ((0..self.wide).contains(&dq) && dr >= 0).then(|| (dr * self.wide + dq) as usize).filter(|&at| at < self.levels.len())
    }

    fn level(&self, tile: Tile) -> Option<i32> {
        self.place(tile).map(|at| self.levels[at]).filter(|&level| level != Self::NONE).map(i32::from)
    }
}

/// An island's ground as its herds go over it.
pub struct Country {
    chart: Chart,
    lie: Lie,
    landings: Vec<Landing>,
    /// How many herds it has left alone
    few: u8,
}

impl Country {
    /// The country of the island of `cloud`, each tile as `ground` says: its
    /// level and whether it is full, or shut to a herd; each landing's ground
    /// is of the habitat `habitat` reads.
    pub fn read(cloud: &world::island::Cloud, ground: impl Fn(i32, i32) -> (i32, bool), habitat: impl Fn(i32, i32) -> Habitat) -> Self {
        let (mut chart, mut levels) = (Chart::default(), Vec::new());
        for chunk in chunks(cloud) {
            let tiles: Vec<(i32, bool)> = chunk_tiles(chunk).map(|(q, r)| ground(q, r)).collect();
            levels.extend(std::iter::zip(chunk_tiles(chunk), &tiles).map(|(tile, &(level, _))| (tile, level)));
            chart.lay(Arc::new(Leaf::climbed(chunk, tiles, Vec::new(), Climb::JUMP).expect("a chunk's tiles")));
        }
        let (sites, mut seen) = (sited(cloud), HashSet::new());
        let landings = cloud
            .landings()
            .filter_map(|(tile, _)| {
                let at = standing(&chart, tile).filter(|&at| seen.insert(at))?;
                let habitat = habitat(tile.0, tile.1);
                Some(Landing { tile, at, habitat, dens: EnemyArchetype::denning_on(habitat).filter(|_| sites.contains(&tile)) })
            })
            .collect();
        Self { chart, lie: Lie::of(&levels), landings, few: HERDS.0 + (cloud.seed % (HERDS.1 - HERDS.0 + 1) as u64) as u8 }
    }

    fn landing(&self, tile: Tile) -> Option<&Landing> {
        self.landings.iter().find(|landing| landing.tile == tile)
    }

    /// The tiles from `from` to `to`, `from` left out; none where nothing
    /// joins them.
    fn route(&self, from: Tile, to: Tile) -> Option<VecDeque<Tile>> {
        let way: Vec<Leg> = self.chart.way(self.chart.ground(from)?, self.chart.ground(to)?)?;
        Some(way.into_iter().flat_map(|leg| self.chart.walk(leg).into_iter().skip(1)).map(|tile| (tile.q, tile.r)).collect())
    }
}

/// The open ground of `tile`, or that of the first tile beside it, a herd can
/// stand on.
fn standing(chart: &Chart, tile: Tile) -> Option<Tile> {
    chart.beside(chart.ground(tile)?).map(|tile| (tile.q, tile.r))
}

/// Whether a player whose feet are on `from` may see a creature on the ground
/// `at`: it is near, or no land of `lie` stands between its camera, wherever
/// that looks, and the creature.
fn sees(lie: &Lie, eye: i32, from: Qrz, at: Qrz) -> bool {
    let far = from.flat_distance(&at);
    if far <= CLEAR || far > PLACE_RANGE {
        return far <= CLEAR;
    }
    let (over, onto) = (from.z + eye, at.z + TALL);
    from.between(at).zip(1..).all(|((tile, _), k)| {
        // The line's level there, `far` times over
        let line = over * (far - k) + onto * k;
        lie.level((tile.q, tile.r)).is_none_or(|level| level * far <= line)
    })
}

/// Whether no player of `players`, by where their feet are, may see `at`.
fn hidden(lie: &Lie, eye: i32, players: &[Qrz], at: Tile) -> bool {
    lie.level(at).is_some_and(|z| !players.iter().any(|&player| sees(lie, eye, player, Qrz { q: at.0, r: at.1, z })))
}

/// Ground no player may see within [`FROM`] tiles of `by`, and the way there
/// from it: the first to serve of [`LOOKS`] tiles drawn about it by `roll`,
/// the nearer the likelier. A way back is the same the other way round.
fn unseen(country: &Country, players: &[Qrz], by: Tile, mut roll: impl FnMut() -> Roll) -> Option<(Tile, VecDeque<Tile>)> {
    let (eye, middle) = (eye(), Qrz { q: by.0, r: by.1, z: 0 });
    // Who is nearest is likeliest to see it, and is asked first
    let mut players: Vec<Qrz> = players.to_vec();
    players.sort_unstable_by_key(|player| player.flat_distance(&middle));
    (0..LOOKS).find_map(|_| {
        let far = CLEAR + ((FROM - CLEAR) as f32 * roll().share().powi(2)) as i32;
        let ring = middle.ring(far as u32);
        let at = ring[roll().pick(ring.len())];
        let at = standing(&country.chart, (at.q, at.r)).filter(|&at| hidden(&country.lie, eye, &players, at))?;
        country.route(by, at).filter(|way| way.len() <= WALK).map(|way| (at, way))
    })
}

/// A search for ground no player sees, off the main thread: it asks of every
/// player near a tile what lies between, and may ask it of many.
type Search = Task<Option<(Tile, VecDeque<Tile>)>>;

fn search(country: &Arc<Country>, players: &Arc<[Qrz]>, by: Tile, seed: Roll) -> Search {
    let (country, players, dice) = (country.clone(), players.clone(), Dice::seeded(seed.share().to_bits() as u64));
    AsyncComputeTaskPool::get().spawn(async move {
        let mut nth = 0u32;
        unseen(&country, &players, by, || {
            nth += 1;
            dice.roll(("unseen", nth))
        })
    })
}

/// How far from its middle an island's shore runs, in tiles.
fn shore(cloud: &world::island::Cloud) -> i32 {
    cloud.shore.iter().map(|&(x, y)| qrz::hex_distance(cloud.tile_at(x, y), cloud.centre)).max().unwrap_or(0)
}

/// The chunks an island's chart is of: every one its land lies on.
fn chunks(cloud: &world::island::Cloud) -> impl Iterator<Item = ChunkId> {
    calculate_visible_chunks(loc_to_chunk(Qrz { q: cloud.centre.0, r: cloud.centre.1, z: 0 }), (shore(cloud) / CHUNK_SPACING) as u8 + 1).into_iter()
}

/// How many tiles a second a herd's place goes.
fn pace(settings: &Settings) -> f32 {
    MOVEMENT_SPEED * 1000.0 * settings.share(Setting::BurdenedPace) * PLACE_PACE / (common::grid::HEX_RADIUS * 3f32.sqrt())
}

/// What a herd is at.
#[derive(Clone, Debug, PartialEq)]
pub enum Doing {
    /// Called, it sets out once this has come and there is ground no one sees
    Waits(Moment),
    /// On its way, the tiles of it still ahead, and how long it has been on
    /// the step to the next
    Goes(VecDeque<Tile>, Duration),
    /// At its landing, for so much of the day
    Grazes(Duration),
}

/// Creatures of one kind that go together.
pub struct Herd {
    kind: ActorIdentity,
    /// How many they are whole, and how many live
    size: u8,
    living: u8,
    /// The landing that is theirs, by its middle; none where they are leaving
    landing: Option<Tile>,
    /// Whether they come to raise the nest that lies broken there
    raises: bool,
    doing: Doing,
    /// Where their place is; of no meaning while they wait
    at: Tile,
    /// The search for ground to set out from, or to be gone on
    search: Option<Search>,
    /// Their engagement and themselves, while they are out in the world
    out: Option<(Entity, Vec<Entity>)>,
}

impl Herd {
    fn called(kind: ActorIdentity, size: u8, landing: Tile, by: Moment) -> Self {
        Self { kind, size, living: size, landing: Some(landing), raises: false, doing: Doing::Waits(by), at: landing, search: None, out: None }
    }
}

/// Every island near a player as its herds go over it, and the herds.
#[derive(Resource, Default)]
pub struct Herds {
    /// Each country, and when it is to be read again
    countries: HashMap<Tile, (Arc<Country>, Moment)>,
    /// The country being read, one at a time
    reading: Option<(Tile, Task<Country>)>,
    herds: HashMap<Tile, Vec<Herd>>,
    /// How many rolls herds have asked for: each its own
    rolls: u64,
}

impl Herds {
    /// Whether the herds of the island in the cell `island` are held, a player
    /// near it.
    pub fn roam(&self, island: Tile) -> bool {
        self.herds.contains_key(&island)
    }

    /// Takes `creature` off its herd as it dies. The last of one takes the
    /// herd with it, which is returned with its island's cell.
    fn died(&mut self, creature: Entity) -> Option<(Tile, Herd)> {
        for (&cell, herds) in &mut self.herds {
            let own = |herd: &Herd| herd.out.as_ref().is_some_and(|(_, creatures)| creatures.contains(&creature));
            let Some(nth) = herds.iter().position(own) else { continue };
            let herd = &mut herds[nth];
            herd.out.as_mut().expect("it is out").1.retain(|&other| other != creature);
            herd.living = herd.living.saturating_sub(1);
            return (herd.living == 0).then(|| (cell, herds.swap_remove(nth)));
        }
        None
    }
}

/// The landings of `country` free for a herd: none of `herds` has one, and no
/// den holds it.
fn free<'c>(country: &'c Country, herds: &[Herd], held: impl Fn(Tile) -> bool) -> Vec<&'c Landing> {
    let taken: HashSet<Tile> = herds.iter().filter_map(|herd| herd.landing).collect();
    country.landings.iter().filter(|landing| !taken.contains(&landing.tile) && !(landing.dens.is_some() && held(landing.tile))).collect()
}

/// Notes the ground of each country that players changed, so it is read
/// again.
pub fn heed_ground(mut herds: ResMut<Herds>, mut changed: MessageReader<TileChanged>, islands: Res<Islands>, time: Res<Time>) {
    let now = Moment::ZERO + time.elapsed();
    let mut cells: HashSet<Tile> = HashSet::new();
    for change in changed.read() {
        cells.extend(islands.cell_of(change.tile.q, change.tile.r));
    }
    for cell in cells {
        if let Some((_, again)) = herds.countries.get_mut(&cell) {
            *again = (*again).min(now + CHANGED);
        }
    }
}

/// Reads the country of each island a player is near, off the main thread
/// and one at a time, once every change kept of its ground is held: anew, and
/// again when that is due. Lets go of those no player is near, and their
/// herds.
pub fn read_countries(
    mut herds: ResMut<Herds>,
    mut changes: ResMut<WorldChanges>,
    islands: Res<Islands>,
    hubs: Res<Hubs>,
    lobby: Res<Lobby>,
    players: Query<(&Loc, &Sent)>,
    time: Res<Time>,
    settings: Res<Settings>,
) {
    let now = Moment::ZERO + time.elapsed();
    let held = &mut *herds;
    if let Some((cell, task)) = &mut held.reading {
        let Some(country) = block_on(poll_once(task)) else { return };
        debug!("herds: the island of {cell:?} has {} landings for them, and {} herds left alone", country.landings.len(), country.few);
        held.countries.insert(*cell, (Arc::new(country), now + settings.lasts(Setting::HerdStretch)));
        held.reading = None;
    }
    let about = lobby.right_values().filter_map(|&player| players.get(player).ok()).filter(|(_, sent)| sent.drawn());
    let near: HashSet<Tile> = about.flat_map(|(loc, _)| islands.cells_about(loc.q, loc.r, 1)).collect();
    held.herds.retain(|cell, herds| near.contains(cell) || herds.iter().any(|herd| herd.out.is_some()));
    held.countries.retain(|cell, _| near.contains(cell) || held.herds.contains_key(cell));
    let mut wanted: Vec<Tile> = near.into_iter().filter(|cell| held.countries.get(cell).is_none_or(|(_, again)| now >= *again)).collect();
    // Those not read at all before those to read again
    wanted.sort_unstable_by_key(|cell| (held.countries.contains_key(cell), *cell));
    for cell in wanted {
        let Some(cloud) = islands.cloud(cell) else { continue };
        // Every chunk is asked after, so those not held come
        if chunks(&cloud).filter(|&chunk| !changes.holds(chunk)).count() > 0 {
            continue;
        }
        let laid = changes.about(cloud.centre, shore(&cloud) + 3 * CHUNK_SPACING);
        let (islands, hubs) = (islands.clone(), hubs.clone());
        held.reading = Some((cell, AsyncComputeTaskPool::get().spawn(async move {
            let ground = |q: i32, r: i32| {
                let level = islands.elevation_at(q, r);
                let cover = laid.get(&(q, r)).copied().unwrap_or_else(|| islands.cover_at(q, r));
                (level, level < 0 || cover.fullness() >= COVER_FULL || hubs.quiet((q, r)))
            };
            Country::read(&cloud, ground, |q, r| islands.habitat_at(q, r))
        })));
        return;
    }
}

/// Hears every frame which creatures died and which herds left the world, and
/// each [`TEND`] calls the herds that are to come, has each go on with what it
/// is at, and brings out every one whose place a player has come near.
#[allow(clippy::too_many_arguments)]
pub fn tend_herds(
    mut herds: ResMut<Herds>,
    mut dens: ResMut<Dens>,
    mut ended: MessageReader<EngagementEnded>,
    mut messages: ParamSet<(MessageReader<Do>, MessageWriter<Do>)>,
    lobby: Res<Lobby>,
    locs: Query<&Loc, Without<Engagement>>,
    fighting: Query<(&Target, Option<&Status>)>,
    map: Res<Map>,
    tuning: Res<Tuning>,
    time: Res<Time>,
    (runtime, dice): (Res<combat::RunTime>, Res<Dice>),
    settings: Res<Settings>,
    hubs: Res<Hubs>,
    mut last: Local<Moment>,
    mut fallen: Local<Vec<(Tile, Herd)>>,
    mut commands: Commands,
) {
    let (now, when) = (Moment::ZERO + time.elapsed(), runtime.when(&time));
    let held = &mut *herds;
    for message in messages.p0().read() {
        if let Do { event: Event::Despawn { ent, died: true } } = message {
            fallen.extend(held.died(*ent));
        }
    }
    for ending in ended.read() {
        for herd in held.herds.values_mut().flatten() {
            herd.out.take_if(|(engagement, _)| *engagement == ending.engagement);
        }
    }
    let since = now.since(*last);
    if since < TEND {
        return;
    }
    *last = now;

    let (pace, day, stretch) = (pace(&settings), !when.is_night(), settings.lasts(Setting::HerdStretch));
    let players: Vec<Qrz> = lobby.right_values().filter_map(|&player| locs.get(player).ok()).map(|loc| **loc - Qrz::Z).collect();
    let near = |(q, r): Tile| players.iter().any(|player| player.flat_distance(&Qrz { q, r, z: 0 }) <= PLACE_RANGE);
    let busy = |creature: &Entity| fighting.get(*creature).is_ok_and(|(target, status)| target.entity.is_some() || status.is_some_and(|status| status.returning));
    let rolls = &mut held.rolls;
    let mut roll = || {
        *rolls += 1;
        dice.roll(("herd", *rolls))
    };
    let mut gone: Vec<(Entity, Vec<Entity>)> = Vec::new();

    let mut cells: Vec<Tile> = held.countries.keys().copied().collect();
    cells.sort_unstable();
    for cell in cells {
        let (country, again) = held.countries.get_mut(&cell).expect("it is one of those held");
        let den = |dens: &Dens, tile: Tile| dens.holds(tile, when, &settings);
        // Who may see any of it: a player off another shore as well
        let about: Arc<[Qrz]> = players.iter().copied().filter(|player| country.landings.iter().any(|landing| player.flat_distance(&Qrz { q: landing.at.0, r: landing.at.1, z: 0 }) <= PLACE_RANGE + FROM)).collect();
        let call = |herds: &mut Vec<Herd>, landing: &Landing, by: Moment, roll: &mut dyn FnMut() -> Roll| {
            let kind = wandering(landing.habitat, [roll(), roll()]);
            let ((few, most), _) = together(kind);
            herds.push(Herd::called(kind, few + roll().pick((most - few + 1) as usize) as u8, landing.tile, by));
        };

        // Come upon, it has its few already, but none where it would be seen
        // to be there of a sudden
        let herds = held.herds.entry(cell).or_insert_with(|| {
            let mut herds = Vec::new();
            for _ in 0..country.few {
                let free = free(country, &herds, |tile| den(&dens, tile));
                let Some(landing) = (!free.is_empty()).then(|| free[roll().pick(free.len())]) else { break };
                call(&mut herds, landing, now, &mut roll);
                if hidden(&country.lie, eye(), &about, landing.at) {
                    let herd = herds.last_mut().expect("just called");
                    (herd.at, herd.doing) = (landing.at, Doing::Grazes(stretch.mul_f32(roll().share())));
                }
            }
            herds
        });

        for (_, herd) in fallen.extract_if(.., |(on, _)| *on == cell) {
            if let Some(nest) = herd.landing.filter(|_| herd.raises) {
                dens.put_off(nest, when);
                continue;
            }
            let mut free = free(country, herds, |tile| den(&dens, tile));
            free.sort_by_key(|landing| (qrz::hex_distance(landing.at, herd.at), landing.tile));
            for landing in free.into_iter().take(CALLED) {
                call(herds, landing, now + settings.lasts(Setting::HerdReturn), &mut roll);
            }
        }
        for landing in &country.landings {
            let Some(archetype) = landing.dens.filter(|_| dens.wants_raising(landing.tile, when, &settings)) else { continue };
            if !herds.iter().any(|herd| herd.landing == Some(landing.tile)) {
                herds.push(Herd { raises: true, ..Herd::called(ActorIdentity::Npc(archetype), GROUP, landing.tile, now) });
            }
        }
        let at_large = |herds: &[Herd]| herds.iter().filter(|herd| !herd.raises).count();
        if at_large(herds) < country.few as usize {
            let free = free(country, herds, |tile| den(&dens, tile));
            if !free.is_empty() {
                call(herds, free[roll().pick(free.len())], now, &mut roll);
            }
        }

        // What a herd's search has come to, once it has: ground still unseen by
        // then, or none
        let found = |search: &mut Option<Search>, by: Tile, roll: &mut dyn FnMut() -> Roll| {
            let found = block_on(poll_once(search.get_or_insert_with(|| self::search(country, &about, by, roll()))))?;
            *search = None;
            Some(found.filter(|(at, _)| hidden(&country.lie, eye(), &about, *at)))
        };
        let mut nth = 0;
        while nth < herds.len() {
            let many = at_large(herds) > country.few as usize;
            let herd = &herds[nth];
            let landing = herd.landing.and_then(|tile| country.landing(tile)).cloned();
            let fights = herd.out.as_ref().is_some_and(|(_, creatures)| creatures.iter().any(busy));
            // Done grazing it goes to another landing, or for good
            let mut next: Option<Tile> = None;
            if let Doing::Grazes(grazed) = herd.doing {
                if landing.is_some() && !fights && grazed >= stretch && !many && herd.living == herd.size {
                    let free = free(country, herds, |tile| den(&dens, tile));
                    next = (!free.is_empty()).then(|| free[roll().pick(free.len())].tile);
                }
            }
            let herd = &mut herds[nth];
            if herd.landing.is_some() && landing.is_none() {
                // Its landing is no herd's now: quiet ground has come over it, or it is built on
                herd.landing = None;
                if let Doing::Waits(_) = herd.doing {
                    herds.swap_remove(nth);
                    continue;
                }
                herd.doing = Doing::Goes(VecDeque::new(), Duration::ZERO);
            }
            match &mut herd.doing {
                Doing::Waits(until) if now >= *until => {
                    let to = landing.expect("one that waits has a landing").at;
                    match found(&mut herd.search, to, &mut roll) {
                        Some(Some((from, way))) => {
                            // Found the way back, it is turned about
                            let way: VecDeque<Tile> = way.into_iter().rev().skip(1).chain([to]).collect();
                            (herd.at, herd.doing) = (from, Doing::Goes(way, Duration::ZERO));
                        }
                        Some(None) => *until = now + SHUT,
                        None => {}
                    }
                }
                Doing::Waits(_) => {}
                Doing::Grazes(grazed) => {
                    *grazed += if day { since } else { Duration::ZERO };
                    if *grazed >= stretch && !fights {
                        if many || herd.living < herd.size {
                            (herd.landing, herd.doing) = (None, Doing::Goes(VecDeque::new(), Duration::ZERO));
                        } else {
                            let to = next.and_then(|tile| Some((tile, country.route(herd.at, country.landing(tile)?.at)?)));
                            *grazed = Duration::ZERO;
                            if let Some((tile, way)) = to.filter(|(_, way)| way.len() <= WALK) {
                                (herd.landing, herd.doing) = (Some(tile), Doing::Goes(way, Duration::ZERO));
                            }
                        }
                    }
                }
                Doing::Goes(way, spent) if way.is_empty() => match landing.filter(|landing| landing.at == herd.at) {
                    Some(landing) if herd.raises => {
                        let herd = herds.swap_remove(nth);
                        info!("den: {} {} raise the nest at {:?} again", herd.living, herd.kind.display_name(), landing.tile);
                        let post = dens.raise(landing.tile, herd.out.as_ref().map(|(engagement, _)| *engagement));
                        if let Some((engagement, creatures)) = herd.out {
                            roam(&creatures, false, &mut commands);
                            commands.entity(engagement).try_insert(Loc::new(post.unwrap_or(Qrz { q: landing.at.0, r: landing.at.1, z: 0 })));
                        }
                        continue;
                    }
                    Some(_) => herd.doing = Doing::Grazes(Duration::ZERO),
                    // Held up on its way, it looks for another from where it is
                    None if herd.landing.is_some() => {
                        *spent = Duration::ZERO;
                        let to = country.landing(herd.landing.expect("it has one")).expect("its landing is there").at;
                        match standing(&country.chart, herd.at).and_then(|from| country.route(from, to)) {
                            Some(on) => *way = on,
                            None => herd.landing = None,
                        }
                    }
                    None if !near(herd.at) || hidden(&country.lie, eye(), &about, herd.at) => {
                        gone.extend(herds.swap_remove(nth).out);
                        continue;
                    }
                    None => {
                        if let Some((_, off)) = standing(&country.chart, herd.at).and_then(|at| found(&mut herd.search, at, &mut roll)).flatten() {
                            *way = off;
                        }
                    }
                },
                Doing::Goes(way, spent) => {
                    let out = herd.out.as_ref();
                    let beside = |creatures: &Vec<Entity>| creatures.iter().filter_map(|creature| locs.get(*creature).ok()).any(|loc| loc.flat_distance(&Qrz { q: herd.at.0, r: herd.at.1, z: 0 }) <= BEHIND);
                    if !fights && out.is_none_or(|(_, creatures)| beside(creatures)) {
                        *spent += since;
                        let shut = !walk(&mut herd.at, way, spent, pace, out.map(|_| &*map));
                        if shut {
                            way.clear();
                            *again = (*again).min(now + SHUT);
                        }
                        if let Some(((engagement, _), (floor, _))) = out.zip(map.get_by_qr(herd.at.0, herd.at.1)) {
                            commands.entity(*engagement).try_insert(Loc::new(floor + Qrz::Z));
                        }
                    }
                }
            }
            if herd.out.is_none() && !matches!(herd.doing, Doing::Waits(_)) && near(herd.at) {
                if let Some((floor, _)) = map.get_by_qr(herd.at.0, herd.at.1) {
                    let below = if herd.raises { PACK_BELOW } else { together(herd.kind).1 };
                    let level = hubs.level(herd.at).saturating_sub(below).max(1);
                    let elevation = |q: i32, r: i32| map.get_by_qr(q, r).map_or(floor.z, |(floor, _)| floor.z);
                    let engagement = spawn_engagement(&tuning, floor + Qrz::Z, herd.kind, Side::WILD, level, NOTICE, 0, elevation, &mut commands, &time);
                    let creatures: Vec<Entity> = (0..herd.living as usize).map(|i| spawn_member(&tuning, engagement, floor + Qrz::Z, i, herd.kind, Side::WILD, level, NOTICE, elevation, &mut commands, &time)).collect();
                    roam(&creatures, true, &mut commands);
                    debug!("herd: {} {} at level {level} at {:?}, bound for {:?}", herd.living, herd.kind.display_name(), herd.at, herd.landing);
                    herd.out = Some((engagement, creatures));
                }
            }
            nth += 1;
        }
    }
    // Of an island let go of since, one killed calls no other
    fallen.clear();

    // One that left takes what it had out with it, as an engagement abandoned
    // goes
    let mut writer = messages.p1();
    for (engagement, creatures) in gone {
        for creature in creatures {
            writer.write(Do { event: Event::Despawn { ent: creature, died: false } });
        }
        commands.entity(engagement).try_despawn();
    }
}

/// Has a herd's place go on along `way` from `at` for the time `spent` on it at
/// `pace` tiles a second: over `map` where the herd is out in the world, no
/// further than that is built. False where the ground there no longer gives its
/// next step.
fn walk(at: &mut Tile, way: &mut VecDeque<Tile>, spent: &mut Duration, pace: f32, map: Option<&Map>) -> bool {
    let step = Duration::from_secs_f32(1.0 / pace);
    while *spent >= step {
        *spent -= step;
        let Some(&next) = way.front() else {
            *spent = Duration::ZERO;
            return true;
        };
        if let Some(map) = map {
            let Some(((from, _), (onto, _))) = map.get_by_qr(at.0, at.1).zip(map.get_by_qr(next.0, next.1)) else {
                *spent = Duration::ZERO;
                return true;
            };
            if !Climb::JUMP.takes(map, from, onto) {
                return false;
            }
        }
        way.pop_front();
        *at = next;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Open flat ground some chunks round the origin, at `level` where that
    /// says.
    fn land(reach: u8, level: impl Fn(Tile) -> i32) -> (Chart, Lie) {
        let (mut chart, mut levels) = (Chart::default(), Vec::new());
        for chunk in calculate_visible_chunks(ChunkId(0, 0), reach) {
            let tiles = chunk_tiles(chunk).map(|tile| (level(tile), false)).collect();
            levels.extend(chunk_tiles(chunk).map(|tile| (tile, level(tile))));
            chart.lay(Arc::new(Leaf::climbed(chunk, tiles, Vec::new(), Climb::JUMP).unwrap()));
        }
        (chart, Lie::of(&levels))
    }

    fn landing(q: i32, dens: Option<EnemyArchetype>) -> Landing {
        Landing { tile: (q, 0), at: (q, 0), habitat: Habitat::Open, dens }
    }

    fn country((chart, lie): (Chart, Lie), landings: Vec<Landing>) -> Country {
        Country { chart, lie, landings, few: 1 }
    }

    fn herd(landing: Option<Tile>, creatures: &[Entity]) -> Herd {
        let engagement = Entity::from_raw_u32(900).unwrap();
        Herd { landing, out: Some((engagement, creatures.to_vec())), ..Herd::called(ActorIdentity::Animal(Animal::Goat), creatures.len() as u8, (0, 0), Moment::ZERO) }
    }

    /// A ridge hides what is behind it, from either side alike, and nothing
    /// hides what is near.
    #[test]
    fn land_between_hides_a_creature_from_a_player() {
        let (_, ridge) = land(8, |(q, _)| if (60..66).contains(&q) { 60 } else { 0 });
        let (_, plain) = land(8, |_| 0);
        let at = |q: i32| Qrz { q, r: 0, z: ridge.level((q, 0)).unwrap() };
        assert!(!sees(&ridge, 24, at(0), at(100)) && !sees(&ridge, 24, at(100), at(0)));
        assert!(sees(&ridge, 24, at(0), at(50)) && sees(&ridge, 24, at(0), at(62)), "what is before it, and on it");
        assert!(sees(&ridge, 24, at(56), at(56 + CLEAR)), "near is seen through anything");
        assert!(sees(&plain, 24, at(0), at(100)), "and on open ground all is");
        assert!(!sees(&plain, 24, at(-60), Qrz { q: PLACE_RANGE - 59, r: 0, z: 0 }), "but what is past where a player is told of an actor");
        assert!(hidden(&ridge, 24, &[at(0), at(-30)], (100, 0)) && !hidden(&ridge, 24, &[at(0), at(120)], (100, 0)), "one player is enough");
    }

    /// Ground to set out from is hidden from every player and joined to the
    /// landing by its way, and where all is seen there is none.
    #[test]
    fn a_herd_sets_out_from_ground_no_one_sees() {
        let ridge = || land(10, |(q, _)| if (40..46).contains(&q) { 60 - (q - 40) * 12 } else if q < 40 { 60 } else { 0 });
        let dice = Dice::seeded(3);
        let mut nth = 0u64;
        let mut roll = || {
            nth += 1;
            dice.roll(("test", nth))
        };
        let open = country(land(10, |_| 0), Vec::new());
        let players = [open.chart.ground((0, 0)).unwrap(), open.chart.ground((30, 0)).unwrap()];
        assert!(unseen(&open, &players, (10, 0), &mut roll).is_none(), "all of a plain is seen");
        let (from, way) = unseen(&open, &[], (10, 0), &mut roll).expect("with no one near any ground will do");
        assert_eq!(way.back(), Some(&from));

        let cut = country(ridge(), Vec::new());
        let over = cut.chart.ground((0, 0)).unwrap();
        for _ in 0..20 {
            let (from, way) = unseen(&cut, &[over], (90, 0), &mut roll).expect("the foot of the ridge is out of sight");
            assert!(hidden(&cut.lie, eye(), &[over], from));
            let mut at = (90, 0);
            for step in way {
                let (a, b) = (cut.chart.ground(at).unwrap(), cut.chart.ground(step).unwrap());
                assert!(a.flat_distance(&b) == 1 && a.z.abs_diff(b.z) <= common::grid::JUMP);
                at = step;
            }
            assert_eq!(at, from);
        }
    }

    /// A landing a herd has, on it or on its way, is no other's, and nor is a
    /// den's while its nest holds it.
    #[test]
    fn a_landing_takes_one_herd() {
        let country = country(land(2, |_| 0), vec![landing(0, None), landing(5, None), landing(10, Some(EnemyArchetype::Juggernaut))]);
        let of = |herds: &[Herd], held: bool| free(&country, herds, |_| held).into_iter().map(|landing| landing.tile.0).collect::<Vec<_>>();
        assert_eq!(of(&[], true), [0, 5]);
        assert_eq!(of(&[], false), [0, 5, 10], "a nest broken, its landing is any herd's");
        assert_eq!(of(&[herd(Some((5, 0)), &[])], false), [0, 10]);
        assert_eq!(of(&[herd(None, &[])], false), [0, 5, 10], "one leaving has none");
    }

    /// The last of a herd to die takes it from the island, and no other does.
    #[test]
    fn a_herd_falls_with_its_last() {
        let [a, b, c] = [1, 2, 3].map(|n| Entity::from_raw_u32(n).unwrap());
        let mut herds = Herds::default();
        herds.herds.insert((4, 5), vec![herd(Some((0, 0)), &[a, b]), herd(Some((5, 0)), &[c])]);
        assert!(herds.died(Entity::from_raw_u32(50).unwrap()).is_none() && herds.died(a).is_none());
        let first = |herds: &Herds| herds.herds[&(4, 5)].iter().find(|herd| herd.landing == Some((0, 0))).map(|herd| (herd.living, herd.size));
        assert_eq!(first(&herds), Some((1, 2)));
        let (cell, fell) = herds.died(b).expect("the last of it");
        assert_eq!((cell, fell.landing, first(&herds)), ((4, 5), Some((0, 0)), None));
    }

    /// A herd's place goes a tile at a time, no further than its way, and holds
    /// the time short of a step.
    #[test]
    fn a_herds_place_goes_a_tile_at_a_time() {
        let (mut at, mut way, mut spent) = ((0, 0), VecDeque::from([(1, 0), (2, 0), (3, 0)]), Duration::ZERO);
        let mut stood = Vec::new();
        for _ in 0..8 {
            spent += Duration::from_millis(250);
            assert!(walk(&mut at, &mut way, &mut spent, 2.0, None));
            stood.push(at.0);
        }
        assert_eq!(stood, [0, 1, 1, 2, 2, 3, 3, 3]);
        assert!(way.is_empty() && spent < Duration::from_millis(500));
    }

    /// The landings of real islands: every one a herd may be called to is open
    /// ground, none of it the sea's, and near every one of them is another a
    /// herd can walk to.
    #[test]
    fn a_real_islands_landings_are_joined() {
        let islands = Islands::new(world::WORLD_SEED, default(), default());
        for cell in islands.cells_about(0, 0, 1).into_iter().take(2) {
            let cloud = islands.cloud(cell).unwrap();
            let ground = |q: i32, r: i32| (islands.elevation_at(q, r), islands.elevation_at(q, r) < 0 || islands.cover_at(q, r).fullness() >= COVER_FULL);
            let began = std::time::Instant::now();
            let country = Country::read(&cloud, ground, |q, r| islands.habitat_at(q, r));
            println!("island {cell:?} in {:.2?}: {} landings, {} herds", began.elapsed(), country.landings.len(), country.few);
            assert!((HERDS.0..=HERDS.1).contains(&country.few) && country.landings.len() > HERDS.1 as usize);
            let sites = sited(&cloud);
            let joined = country.landings.iter().filter(|landing| {
                let stand = country.chart.ground(landing.at).unwrap();
                assert!(stand.z >= 0 && country.chart.node(stand).is_some() && (landing.dens.is_none() || sites.contains(&landing.tile)));
                country.landings.iter().any(|other| other.at != landing.at && country.route(landing.at, other.at).is_some_and(|way| way.len() <= WALK))
            });
            assert!(joined.count() * 10 >= country.landings.len() * 9);
        }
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
        let country = Country::read(&cloud, ground, |q, r| islands.habitat_at(q, r));
        let pairs = country.landings.windows(2).filter_map(|pair| country.route(pair[0].at, pair[1].at));
        let ways: Vec<Vec<Tile>> = pairs.filter(|way| way.len() > TILES / 2).map(|way| way.into_iter().take(TILES).collect()).take(8).collect();
        assert!(!ways.is_empty(), "some landing is joined to another");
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
