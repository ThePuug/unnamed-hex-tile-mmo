//! Dens: where creatures live, as the server puts them and players leave
//! them.
//!
//! A den may stand anywhere, and the world knows nothing of one. The server
//! puts a few on each island, on the narrowest of its landings ([`sited`]),
//! all known from the first of them on ([`Dens::settle`]), and what dens on
//! one is by the ground there, told as its chunk is generated
//! ([`Dens::found`]); in the open nothing does. A nest stands on every site
//! unless it was broken: the country is full where no one has been,
//! and only what players changed is kept. A den is a nest and the pack that
//! lives in it. The nest is an actor of its own, standing where the den is
//! drawn, that a player targets and strikes; its pack lives round it in
//! groups, each an engagement at a post of its own. A creature with nothing
//! to fight strolls round its post (`combat::behaviour::chase::STROLL`) and
//! takes a target from [`NOTICE`] tiles of where it then is, alone: none
//! calls another, of its group or the next. So the gaps in a pack open and
//! close, and when a player steps in says how much of it comes. While the
//! nest stands it brings back one of its pack's dead every
//! `Setting::PackReturn`.
//!
//! Breaking the nest leaves the den broken, drawn as its wreck, whatever of
//! its pack still lives the last of it, and its landing any herd's. It is due
//! to be raised `Setting::NestReturn` after it broke, by the calendar, seen or
//! not. Where a player is near its island creatures of its kind walk in and
//! raise it (`herds`), the first of its pack; elsewhere it is raised where it
//! lies ([`Dens::grow`]).
//!
//! A nest's creatures are at the level of the country where it stands
//! (`Hubs::level`), read as they are made: a hub's push lowers them as the
//! country gives way to it. On quiet ground (`Hubs::quiet`) no nest stands
//! and no group has its post, and no site there raises a nest.
//!
//! A den outlives the server where it stands (`at`), and a broken nest when it
//! broke: whatever keeps the world is told of each that
//! changes ([`Dens::take_changed`], [`Dens::take_changed_nests`]) and
//! recalls those it kept as the server starts, so one a player has found is
//! seen from afar by every player after. A nest and its pack do not, and
//! come back whole as a player nears; the ground a den clears is laid again
//! when it next stands.
//!
//! A den is drawn about the tile its pack first stood on, as its
//! archetype's model, standing or wrecked, its seed and turn its site's:
//! its pieces' circles stand on the map for every walker to go round, the
//! ground it stands on and [`OPEN`] tiles past it is cleared of what grows
//! and of boulders as long as it stands, thinning back into what stood
//! there over [`common_bevy::den::THIN`] more, so the den is seen over the
//! wood round it (`show_dens`), and every player within the far ground's
//! reach is told of it as it is (`places`). A den is drawn once the map
//! holds all the ground it clears, which is cleared from the map's tiles,
//! never read from the world's generator: that may be busy building
//! elsewhere for longer than a frame.

use std::{collections::{HashMap, HashSet}, time::Duration};

use bevy::prelude::*;
use qrz::{Qrz, DIRECTIONS};

use combat::engagement::{Engagement, EngagementMember, Members};
use common::den::Habitat;
use common_bevy::{
    archetype::{calculate_enemy_attributes, EnemyArchetype},
    den::{cleared_cover, cleared_ground, DenLook, OPEN},
    hubs::Hubs,
    message::{Do, Event},
    moment::Moment,
    settings::{Setting, Settings},
    systems::When,
    chunk::{calculate_visible_chunks, loc_to_chunk, ChunkId, CHUNK_RADIUS, CHUNK_SPACING},
    components::{
        behaviour::Side,
        entity_type::{actor::{ActorIdentity, ActorImpl, Origin}, EntityType},
        Loc,
    },
    place::Place,
    plugins::nntree::NearestNeighbor,
    resources::map::Map,
    systems::combat::resources::Fighter,
    tuning::Tuning,
};

use crate::{
    resources::{islands::Islands, Lobby},
    systems::{gathering::Ground, herds::Herds, places::Places},
};

type Tile = (i32, i32);

/// How near a player a den's nest and pack are out in the world, in
/// tiles: as far as a player is told of an actor (`aoi::AOI_RADIUS`),
/// which is as far as the tiles are drawn, so no nest comes to stand on
/// ground a player already sees
pub const PLACE_RANGE: i32 = crate::systems::aoi::AOI_RADIUS;

/// Chunks round a player's that hold every site within [`PLACE_RANGE`]:
/// the player stands anywhere in its chunk and a site anywhere in its own
const PLACE_CHUNKS: u8 = ((PLACE_RANGE + 2 * CHUNK_RADIUS + CHUNK_SPACING - 1) / CHUNK_SPACING) as u8;

/// How often dens are tended: packs brought back, broken nests raised
const TEND: Duration = Duration::from_secs(1);

/// The fewest and the most groups a den's pack stands in; a site's roll
/// says which
pub const GROUPS: (u8, u8) = (2, 4);

/// How many creatures a group holds when whole, where the country is hard
/// enough for so many ([`together`])
pub const GROUP: u8 = 2;

/// How far from its nest a group past the first stands, in tiles
pub const GROUP_REACH: i32 = 9;

/// How far a den's creature takes a target from, in tiles: nearer than
/// its groups' posts stand apart, so two creatures strolled apart are
/// pulled one at a time
pub const NOTICE: u32 = 7;

/// How many levels lower each of those that go together stands for every one
/// past the first: what one more adds to a fight, the level takes away, so
/// whatever a player meets asks about as much of it as one creature of the
/// country's level does, and pays about as much.
const FOR_EACH: u8 = 2;

/// The level each of `many` creatures that go together is at where the country
/// is at `country`.
pub fn each_at(country: u8, many: u8) -> u8 {
    country.saturating_sub(FOR_EACH * many.saturating_sub(1)).max(1)
}

/// The most that go together where the country is at `country`: as many as leaves
/// each at level 1 or over. One more would be no lower than the rest, and by the
/// haven a new player would meet several of its own level at once.
pub fn together(country: u8) -> u8 {
    1 + country.saturating_sub(1) / FOR_EACH
}

/// How many tiles a den's search for dry ground round its site may look at
const SEARCH: usize = 400;

/// The fewest tiles between two dens: the sites of a clump stand further
/// apart, and two under one water would else take the same shore.
pub const APART: i32 = 24;

// A hub's quiet ground is as wide as a den's creature follows a target
// from its post, or a nest just past it still sends its pack to the wall.
const _: () = assert!(common_bevy::hubs::QUIET as i32 == combat::behaviour::LEASH_DISTANCE);
const _: () = assert!((NOTICE as i32) < GROUP_REACH, "a creature is noticed alone only from nearer than the next post stands");

/// How many dens an island has, fewest and most.
const FEW: [u64; 2] = [2, 6];

/// The tiles the server puts a den on, of the island `cloud` is of: a few
/// of its landings, as many as its own number says, and the narrowest, so
/// the broad ones are left to build on.
pub fn sited(cloud: &world::island::Cloud) -> Vec<(i32, i32)> {
    let few = FEW[0] + cloud.seed % (FEW[1] - FEW[0] + 1);
    let mut landings: Vec<((i32, i32), f64)> = cloud.landings().collect();
    landings.sort_by(|a, b| a.1.total_cmp(&b.1));
    landings.into_iter().take(few as usize).map(|(tile, _)| tile).collect()
}

/// Every island with ground near the tile `(q, r)`, by its cell, each with the
/// tiles its den sites are on.
pub fn sites_about(islands: &Islands, (q, r): Tile) -> Vec<(Tile, Vec<Tile>)> {
    islands.cells_about(q, r, 1).into_iter().filter_map(|cell| Some((cell, sited(&islands.cloud(cell)?)))).collect()
}

/// What a chunk says of dens as it is generated: the islands about it,
/// each with the tiles its sites are on, and what the ground is at each
/// site on the chunk's own.
#[derive(Default)]
pub struct Found {
    pub islands: Vec<(Tile, Vec<Tile>)>,
    pub grounds: Vec<(Tile, Habitat)>,
}

impl Found {
    pub fn on(chunk: ChunkId, islands: &Islands) -> Self {
        let tiles: Vec<Tile> = common_bevy::chunk::chunk_tiles(chunk).collect();
        let about = sites_about(islands, tiles[0]);
        let grounds = about.iter().flat_map(|(_, sites)| sites).filter(|site| tiles.contains(site)).map(|&(q, r)| ((q, r), islands.habitat_at(q, r))).collect();
        Self { islands: about, grounds }
    }
}

/// A den site, and the den on it, if one has come out there.
#[derive(Clone, Debug)]
pub struct Site {
    /// Its column, at no height
    pub tile: Qrz,
    /// The cell of the island it is on
    pub island: Tile,
    /// What its ground is, once that is generated; no den comes out on it
    /// before
    pub habitat: Option<Habitat>,
    pub den: Option<Den>,
}

/// A den: the nest on a site and the pack that lives in it, and where it
/// stands. Whether its nest stands or is broken is [`Dens::broken`]'s to say.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Den {
    pub archetype: EnemyArchetype,
    /// How many groups its pack stands in when whole
    pub groups: u8,
    /// Where its nest stands, on dry ground near the site; none until it
    /// has first stood
    pub at: Option<Qrz>,
    /// What of it is out in the world
    pub out: Out,
}

/// What a den has out in the world: nothing while no player is near.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Out {
    /// Its nest, a member of its first group's engagement; none once it
    /// is broken, or gone with that group
    pub nest: Option<Entity>,
    /// Each group's engagement; none for a group with no one left of it
    pub groups: [Option<Entity>; GROUPS.1 as usize],
    /// When the nest began on bringing back one of its dead, while it is
    /// short of any
    pub refill: Option<Moment>,
}

/// Every den site of the islands settled, by the chunk it lies in, with
/// the dens on them; and every nest that is broken, wherever it is.
#[derive(Resource, Default)]
pub struct Dens {
    sites: HashMap<ChunkId, Vec<Site>>,
    /// The islands settled, by their cells
    settled: HashSet<Tile>,
    /// When each broken nest broke, on the calendar, by its site's tile
    broken: HashMap<Tile, When>,
    /// Sites whose den came to stand somewhere or went since the last
    /// [`Dens::take_changed`].
    changed: Vec<Qrz>,
    /// Sites whose nest broke or was raised since the last
    /// [`Dens::take_changed_nests`].
    changed_nests: Vec<Tile>,
}

impl Dens {
    /// Has the island in the cell `island` hold the sites on `tiles`, all it
    /// has; one settled already keeps its own, dens and all.
    pub fn settle(&mut self, island: Tile, tiles: &[Tile]) {
        if !self.settled.insert(island) {
            return;
        }
        for &(q, r) in tiles {
            let tile = Qrz { q, r, z: 0 };
            self.sites.entry(loc_to_chunk(tile)).or_default().push(Site { tile, island, habitat: None, den: None });
        }
    }

    fn site(&self, (q, r): Tile) -> Option<&Site> {
        let tile = Qrz { q, r, z: 0 };
        self.sites.get(&loc_to_chunk(tile))?.iter().find(|site| site.tile == tile)
    }

    fn site_mut(&mut self, (q, r): Tile) -> Option<&mut Site> {
        let tile = Qrz { q, r, z: 0 };
        self.sites.get_mut(&loc_to_chunk(tile))?.iter_mut().find(|site| site.tile == tile)
    }

    /// Notes what a chunk generated says of dens: one may come out from
    /// here on at each site whose ground it told.
    pub fn found(&mut self, found: Found) {
        for (island, tiles) in &found.islands {
            self.settle(*island, tiles);
        }
        for (tile, habitat) in found.grounds {
            if let Some(site) = self.site_mut(tile) {
                site.habitat = Some(habitat);
            }
        }
    }

    /// Lays `den`, kept from an earlier run, on the site at `tile`, where
    /// that has none; whether there is such a site.
    pub fn recall(&mut self, tile: (i32, i32), den: Den) -> bool {
        self.site_mut(tile).map(|site| site.den.get_or_insert(den)).is_some()
    }

    /// Has the nest on the site at `tile` broken since `since`, in an earlier
    /// run.
    pub fn recall_broken(&mut self, tile: Tile, since: When) {
        self.broken.insert(tile, since);
    }

    /// The sites whose den changed since the last call: came to stand
    /// somewhere, or went.
    pub fn take_changed(&mut self) -> Vec<Qrz> {
        std::mem::take(&mut self.changed)
    }

    /// The sites whose nest broke or was raised since the last call.
    pub fn take_changed_nests(&mut self) -> Vec<Tile> {
        std::mem::take(&mut self.changed_nests)
    }

    /// When the nest on the site at `tile` broke; none where it stands.
    pub fn broken(&self, tile: Tile) -> Option<When> {
        self.broken.get(&tile).copied()
    }

    /// Whether the nest on the site at `tile` is broken and due by `now` to be
    /// raised again.
    fn due(&self, tile: Tile, now: When, settings: &Settings) -> bool {
        self.broken(tile).is_some_and(|since| now >= since + settings.lasts(Setting::NestReturn))
    }

    /// Whether a landing that is a den's site is that den's, and no herd's: its
    /// nest stands, or is due to be raised.
    pub fn holds(&self, tile: Tile, now: When, settings: &Settings) -> bool {
        self.broken(tile).is_none() || self.due(tile, now, settings)
    }

    /// Whether creatures are to walk in and raise the nest on the site at
    /// `tile` by `now`: it is due, and its wreck lies there.
    pub fn wants_raising(&self, tile: Tile, now: When, settings: &Settings) -> bool {
        self.due(tile, now, settings) && self.site(tile).is_some_and(|site| site.den.is_some_and(|den| den.at.is_some()))
    }

    fn breaks(&mut self, tile: Tile, now: When) {
        self.broken.insert(tile, now);
        self.changed_nests.push(tile);
    }

    /// Has the nest on the site at `tile` wait its whole time again from
    /// `now`: those who came to raise it were killed.
    pub fn put_off(&mut self, tile: Tile, now: When) {
        if self.broken.contains_key(&tile) {
            self.breaks(tile, now);
        }
    }

    /// Raises the nest on the site at `tile`, by those of the engagement `by`
    /// where they are out in the world: they are its pack's first group from
    /// here on. Returns where the nest stands.
    pub fn raise(&mut self, tile: Tile, by: Option<Entity>) -> Option<Qrz> {
        self.broken.remove(&tile);
        self.changed_nests.push(tile);
        let den = self.site_mut(tile)?.den.as_mut()?;
        // Any left of the pack it had are one of its later groups
        if let Some(by) = by {
            let last = den.out.groups[0].replace(by);
            if let Some(free) = den.out.groups[1..].iter_mut().find(|group| group.is_none()).filter(|_| last.is_some()) {
                *free = last;
            }
        }
        den.at
    }

    /// Whether a den's nest stands within `reach` tiles of `tile`.
    pub fn stands_within(&self, tile: Qrz, reach: i32) -> bool {
        self.sites.values().flatten().any(|site| {
            site.den.is_some_and(|den| den.at.unwrap_or(site.tile).flat_distance(&tile) <= reach) && self.broken((site.tile.q, site.tile.r)).is_none()
        })
    }

    /// The den on the site at `tile` that has stood, as it is.
    pub fn den_on(&self, tile: Qrz) -> Option<Den> {
        let tile = Qrz { z: 0, ..tile };
        self.sites.get(&loc_to_chunk(tile))?.iter().find(|site| site.tile == tile)?.den.filter(|den| den.at.is_some())
    }

    /// Notes that `engagement` is gone from the world, and the group that
    /// was it. The one a nest stands with goes only abandoned, and takes
    /// the nest with it.
    pub fn ended(&mut self, engagement: Entity) {
        for den in self.sites.values_mut().flatten().filter_map(|site| site.den.as_mut()) {
            let Some(group) = den.out.groups.iter().position(|group| *group == Some(engagement)) else { continue };
            den.out.groups[group] = None;
            if group == 0 {
                den.out.nest = None;
            }
        }
    }

    /// Notes that `actor` died at `now`: the nest of a den, that nest is
    /// broken from then, and what lives of its pack is the last of it.
    pub fn died(&mut self, actor: Entity, now: When) {
        let Some(site) = self.sites.values_mut().flatten().find(|site| site.den.is_some_and(|den| den.out.nest == Some(actor))) else { return };
        let tile = (site.tile.q, site.tile.r);
        if let Some(den) = site.den.as_mut() {
            (den.out.nest, den.out.refill) = (None, None);
        }
        self.breaks(tile, now);
    }

    /// Raises every broken nest due by `now` where it lies, but on the islands
    /// `walked` names, to which creatures come to raise them, and on any tile
    /// `hubs` keeps quiet.
    pub fn grow(&mut self, now: When, hubs: &Hubs, settings: &Settings, walked: impl Fn(Tile) -> bool) {
        let mut due: Vec<Tile> = self.broken.keys().copied().filter(|&tile| self.due(tile, now, settings) && !hubs.quiet(tile)).collect();
        due.retain(|&tile| !(self.wants_raising(tile, now, settings) && self.site(tile).is_some_and(|site| walked(site.island))));
        due.sort_unstable();
        for tile in due {
            self.raise(tile, None);
        }
    }
}

/// An engagement gone from the world: every member dead, or abandoned
/// unwatched.
#[derive(Message, Clone, Copy, Debug)]
pub struct EngagementEnded {
    pub engagement: Entity,
}

/// The nearest dry ground the server has materialized to `site`, not
/// `quiet` and [`APART`] from every den of `taken`, walking out by
/// neighbour offsets, and the tile its pack stands on there: the floor's,
/// a level up. None where none lies within [`SEARCH`] tiles.
pub fn dry_ground_near(map: &Map, site: Qrz, taken: &[Qrz], quiet: impl Fn(Qrz) -> bool) -> Option<Qrz> {
    let mut seen = std::collections::HashSet::from([(site.q, site.r)]);
    let mut frontier = std::collections::VecDeque::from([(site.q, site.r)]);
    while let Some((q, r)) = frontier.pop_front() {
        if let Some((floor, _)) = map.get_by_qr(q, r) {
            if map.water_at(q, r).is_none() && !quiet(floor) && taken.iter().all(|den| den.flat_distance(&floor) >= APART) {
                return Some(floor + Qrz::Z);
            }
        }
        if seen.len() >= SEARCH {
            continue;
        }
        for d in DIRECTIONS {
            let next = (q + d.q, r + d.r);
            if seen.insert(next) {
                frontier.push_back(next);
            }
        }
    }
    None
}

/// Where the `group`th of the `groups` a den on `site` holds stands, its
/// nest on `at`: the first with the nest, the others [`GROUP_REACH`] out,
/// set evenly round it at the site's own turn, each on dry ground the map
/// holds there that is not `quiet`, and with the nest where it holds none.
fn post(map: &Map, site: Qrz, at: Qrz, group: usize, groups: u8, quiet: impl Fn(Qrz) -> bool) -> Qrz {
    if group == 0 {
        return at;
    }
    let outer = (groups as usize).saturating_sub(1).max(1);
    let turn = common::sway(site.q, site.r, common::TILE_SLOTS as usize).variation as usize;
    let step = DIRECTIONS[(turn + (group - 1) * DIRECTIONS.len() / outer) % DIRECTIONS.len()];
    let (q, r) = (at.q + step.q * GROUP_REACH, at.r + step.r * GROUP_REACH);
    match map.get_by_qr(q, r) {
        Some((floor, _)) if map.water_at(q, r).is_none() && !quiet(floor) => floor + Qrz::Z,
        _ => at,
    }
}

/// How long the country takes to give way a level to a hub:
/// `Setting::LevelMinutes`.
pub fn giving_way(settings: &Settings) -> Duration {
    settings.lasts(Setting::LevelMinutes)
}

/// Ages every hub to the calendar's moment, and holds who played of late
/// to it.
pub fn age_hubs(mut hubs: ResMut<Hubs>, settings: Res<Settings>, runtime: Res<combat::RunTime>, time: Res<Time>, playing: Query<&crate::systems::characters::Character>) {
    let now = runtime.when(&time);
    hubs.age(now, giving_way(&settings));
    hubs.seen(playing.iter().map(|character| character.0), now);
}

/// Hears every frame which engagements left the world and which nests
/// were broken, and each [`TEND`] raises the broken nests due where no one is
/// near, takes the den off every site near a player that has come to lie on
/// quiet ground, or whose den has, and each group whose post has, brings out the nest of a den that stands without it and
/// each group its pack is without, and brings back one of a short pack's dead when its time
/// comes. A pack stands on the ground the map holds, never read from the
/// world's generator, which may be busy building elsewhere for longer
/// than a frame.
#[allow(clippy::too_many_arguments)]
pub fn tend_dens(
    mut dens: ResMut<Dens>,
    mut ended: MessageReader<EngagementEnded>,
    mut messages: ParamSet<(MessageReader<Do>, MessageWriter<Do>)>,
    lobby: Res<Lobby>,
    players: Query<&Loc>,
    engagements: Query<(&Loc, Option<&Members>), With<Engagement>>,
    map: Res<Map>,
    tuning: Res<Tuning>,
    time: Res<Time>,
    runtime: Res<combat::RunTime>,
    settings: Res<Settings>,
    dice: Res<combat::dice::Dice>,
    hubs: Res<Hubs>,
    herds: Res<Herds>,
    mut next: Local<Moment>,
    mut commands: Commands,
) {
    let now = Moment::ZERO + time.elapsed();
    // What is kept of a nest, when it broke, is the calendar's
    let when = runtime.when(&time);
    for message in messages.p0().read() {
        if let Do { event: Event::Despawn { ent, died: true } } = message {
            dens.died(*ent, when);
        }
    }
    for ending in ended.read() {
        dens.ended(ending.engagement);
    }
    if now < *next {
        return;
    }
    *next = now + TEND;
    dens.grow(when, &hubs, &settings, |island| herds.roam(island));

    let Dens { sites, broken, changed, changed_nests, .. } = &mut *dens;
    let mut taken: Vec<Qrz> = sites.values().flatten().filter_map(|site| site.den?.at).collect();
    let mut quieted: Vec<Entity> = Vec::new();
    let map = &*map;
    let quiet = |tile: Qrz| hubs.quiet((tile.q, tile.r));

    for &player in lobby.right_values() {
        let Ok(loc) = players.get(player) else { continue };
        for chunk in calculate_visible_chunks(loc_to_chunk(**loc), PLACE_CHUNKS) {
            let Some(sites) = sites.get_mut(&chunk) else { continue };
            for site in sites.iter_mut().filter(|site| site.tile.flat_distance(loc) <= PLACE_RANGE) {
                let Some(archetype) = site.habitat.and_then(EnemyArchetype::denning_on) else { continue };
                let on = (site.tile.q, site.tile.r);
                if quiet(site.tile) || site.den.and_then(|den| den.at).is_some_and(quiet) {
                    if let Some(den) = site.den.take() {
                        info!("den gone from quiet ground at ({}, {})", site.tile.q, site.tile.r);
                        quieted.extend(den.out.groups.iter().flatten());
                        changed.push(site.tile);
                    }
                    broken.entry(on).or_insert_with(|| {
                        changed_nests.push(on);
                        when
                    });
                    continue;
                }
                if let Some(den) = &mut site.den {
                    quieted.extend(den.out.groups.iter_mut().filter_map(|group| group.take_if(|group| engagements.get(*group).is_ok_and(|(post, _)| quiet(**post)))));
                }
                if broken.contains_key(&on) {
                    continue;
                }
                let den = site.den.get_or_insert_with(|| Den {
                    archetype,
                    // Rolled by the site, so a seed packs the same dens
                    groups: GROUPS.0 + dice.roll(("pack", site.tile)).pick((GROUPS.1 - GROUPS.0 + 1) as usize) as u8,
                    at: None,
                    out: Out::default(),
                });
                // An engagement with no member left is on its way out
                let held = |group: Option<Entity>| group.filter(|&group| engagements.get(group).is_ok_and(|(_, members)| members.is_some()));
                let mut out = den.out;
                if let (Some(nest), Some(at)) = (out.nest, den.at) {
                    let country = hubs.level((at.q, at.r));
                    let whole = GROUP.min(together(country));
                    let each = each_at(country, whole);
                    let living = |group: Option<Entity>| {
                        group.and_then(|group| engagements.get(group).ok()).map_or(0, |(_, members)| members.map_or(0, |members| members.all().filter(|&member| member != nest).count()))
                    };
                    let short = (0..den.groups as usize).find(|&group| living(out.groups[group]) < whole as usize);
                    out.refill = match (short, out.refill) {
                        (None, _) => None,
                        (Some(_), None) => Some(now),
                        (Some(group), Some(began)) if now.since(began) >= settings.lasts(Setting::PackReturn) => {
                            let post = post(map, site.tile, at, group, den.groups, quiet);
                            match held(out.groups[group]) {
                                Some(held) => {
                                    let place = combat::engagement::places(map, post, living(Some(held)) + 1).pop().expect("a place to each");
                                    combat::engagement::spawn_member(&tuning, held, place, ActorIdentity::Npc(den.archetype), Side::WILD, each, NOTICE, &mut commands, &time);
                                }
                                None => {
                                    out.groups[group] = Some(combat::engagement::spawn_engagement(&tuning, post, ActorIdentity::Npc(den.archetype), Side::WILD, each, NOTICE, 1, map, &mut commands, &time));
                                }
                            }
                            None
                        }
                        (_, waiting) => waiting,
                    };
                    den.out = out;
                    continue;
                }
                let Some(at) = den.at.or_else(|| dry_ground_near(map, site.tile, &taken, quiet)) else { continue };
                if den.at.is_none() {
                    taken.push(at);
                    changed.push(site.tile);
                }
                let level = hubs.level((at.q, at.r));
                let whole = GROUP.min(together(level));
                info!("den of {} groups of {:?} at level {level} at ({}, {})", den.groups, den.archetype, at.q, at.r);
                den.at = Some(at);
                // One raised by some of its pack has them, and brings the rest
                // back one at a time
                let some = out.groups.iter().any(|&group| held(group).is_some());
                for group in 0..den.groups as usize {
                    if held(out.groups[group]).is_none() && (group == 0 || !some) {
                        let post = post(map, site.tile, at, group, den.groups, quiet);
                        out.groups[group] = Some(combat::engagement::spawn_engagement(&tuning, post, ActorIdentity::Npc(den.archetype), Side::WILD, each_at(level, whole), NOTICE, whole, map, &mut commands, &time));
                    }
                }
                out.nest = Some(spawn_nest(&tuning, out.groups[0].expect("a den has a first group"), at, den.archetype, level, &mut commands, &time));
                den.out = out;
            }
        }
    }

    // A den gone from quiet ground takes what it had out with it, as an
    // engagement abandoned goes
    let mut writer = messages.p1();
    for group in quieted {
        for member in engagements.get(group).ok().and_then(|(_, members)| members).into_iter().flat_map(|members| members.all()) {
            writer.write(Do { event: Event::Despawn { ent: member, died: false } });
        }
        commands.entity(group).try_despawn();
    }
}

/// Spawns the nest of a den of `archetype` at `level` on `at`, a member of
/// its `pack`'s engagement, so it leaves the world when that does. It is an
/// actor with health and a side and nothing to act with: no heading, so it
/// picks no target, is never flanked and is never dragged.
fn spawn_nest(tuning: &Tuning, pack: Entity, at: Qrz, archetype: EnemyArchetype, level: u8, commands: &mut Commands, time: &Time) -> Entity {
    let profile = archetype.profile();
    let typ = EntityType::Actor(ActorImpl {
        origin: Origin::Evolved,
        approach: profile.approach,
        resilience: profile.resilience,
        identity: ActorIdentity::Nest(archetype),
    });
    let loc = Loc::new(at);
    let fighter = Fighter::new(tuning, calculate_enemy_attributes(level, archetype), Moment::ZERO + time.elapsed());
    let nest = commands.spawn((typ, loc, fighter, Side::WILD, EngagementMember(pack))).id();
    commands.entity(nest).insert(NearestNeighbor::new(nest, loc));
    nest
}

/// The den on `site` as drawn, about the tile its nest stands on, once
/// it has first stood, as its wreck where its nest is `broken`: its seed
/// and turn the site's own, from a slot past the tile's, so no tree's
/// sway is its.
pub fn shown(site: &Site, broken: bool) -> Option<(Qrz, DenLook)> {
    let den = site.den?;
    let at = den.at?;
    let sway = common::sway(site.tile.q, site.tile.r, common::TILE_SLOTS as usize);
    let look = DenLook {
        archetype: den.archetype,
        seed: (sway.variation % 256) as u8,
        yaw: sway.yaw as f32,
        cleared: broken,
    };
    Some((at, look))
}

/// `now` with every growth and boulder a den took of `stood`, leaving
/// `left`, back where it stood, but for those whose slots something has
/// come to since.
fn laid_back(now: common::Cover, stood: common::Cover, left: common::Cover) -> common::Cover {
    let taken = |site| left.growth(site) == common::Content::Empty;
    let grown = stood.filled().filter(|&(site, growth)| taken(site) && now.has_room(site, growth)).fold(now, |cover, (site, growth)| cover.with(site, growth));
    stood.boulders().filter(|&k| !left.boulder(k) && now.content(k) == common::Content::Empty).fold(grown, |cover, k| cover.with_boulder(k))
}

/// A den drawn on the map: how, and each tile of its ground it cleared,
/// with its cover before and after, laid back when it goes.
pub struct Drawn {
    look: DenLook,
    took: Vec<((i32, i32), common::Cover, common::Cover)>,
}

/// Lays back what each den gone from the map took and takes its circles
/// off, stands every den's circles on the map as it now is, clears the
/// ground of each that has come to stand once the map holds all of it,
/// and has what stands of them told ([`Places`]).
pub fn show_dens(
    dens: Res<Dens>,
    map: Res<Map>,
    mut ground: Ground,
    mut places: ResMut<Places>,
    mut drawn: Local<HashMap<Qrz, Drawn>>,
    mut writer: MessageWriter<Do>,
) {
    let now: HashMap<Qrz, DenLook> = dens.sites.values().flatten().filter_map(|site| shown(site, dens.broken((site.tile.q, site.tile.r)).is_some())).collect();
    drawn.retain(|at, den| {
        if now.contains_key(at) {
            return true;
        }
        map.set_solids((at.q, at.r), &[]);
        for &((q, r), stood, left) in &den.took {
            let Some(now) = ground.cover(q, r) else { continue };
            let back = laid_back(now, stood, left);
            // A tile players changed is kept whole, so what is laid back on
            // it is kept with it
            if now == left {
                ground.put(&mut writer, q, r, back);
            } else {
                ground.set(&mut writer, q, r, back);
            }
        }
        false
    });
    for (&at, &look) in &now {
        if let Some(den) = drawn.get_mut(&at) {
            if den.look != look {
                map.set_solids((at.q, at.r), &look.circles());
                den.look = look;
            }
            continue;
        }
        let Some(standing) = cleared_ground(at, &look)
            .map(|(tile, ring)| Some((tile, ring, ground.cover(tile.q, tile.r)?)))
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        map.set_solids((at.q, at.r), &look.circles());
        let open = look.clearing() + OPEN;
        let mut took = Vec::new();
        for (tile, ring, stood) in standing {
            let cleared = cleared_cover(stood, (tile.q, tile.r), ring, open);
            if cleared != stood {
                ground.put(&mut writer, tile.q, tile.r, cleared);
                took.push(((tile.q, tile.r), stood, cleared));
            }
        }
        drawn.insert(at, Drawn { look, took });
    }

    // One whose ground this server does not hold is told of as it was
    // kept, and one told of stays so while its ground comes.
    places.keep(|at, place| !matches!(place, Place::Den(_)) || now.contains_key(at));
    for (&at, &look) in &now {
        if drawn.contains_key(&at) || places.holds(at) || map.get_by_qr(at.q, at.r).is_none() {
            places.put(at, Place::Den(look));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: Duration = Duration::from_secs(86_400);

    /// A den out in the world on a site at `q`, of the island `(q, 0)`, its
    /// nest and the engagements of its two groups.
    fn out(dens: &mut Dens, q: i32, from: u32) -> (Qrz, Entity, [Entity; 2]) {
        let site = Qrz { q, r: 0, z: 0 };
        let [nest, one, two] = [0, 1, 2].map(|k| Entity::from_raw_u32(from + k).unwrap());
        dens.settle((q, 0), &[(q, 0)]);
        dens.site_mut((q, 0)).unwrap().den = Some(Den {
            archetype: EnemyArchetype::Juggernaut,
            groups: 2,
            at: Some(site),
            out: Out { nest: Some(nest), groups: [Some(one), Some(two), None, None], refill: None },
        });
        (site, nest, [one, two])
    }

    /// Nothing stands under level 1, alone or with others, and where the country
    /// is harder more go together and each is the lower for it.
    #[test]
    fn no_more_go_together_than_the_country_is_hard_enough_for() {
        for country in 1..=60u8 {
            let most = together(country);
            assert!(most >= 1 && most >= together(country - 1).max(1));
            assert_eq!(each_at(country, 1), country, "one alone is at the country's level");
            for many in 2..=most {
                assert!(each_at(country, many) >= 1 && each_at(country, many) < each_at(country, many - 1), "{many} at {country}");
            }
        }
        assert_eq!((together(1), together(2)), (1, 1), "a player that begins meets one at a time");
    }

    #[test]
    fn a_den_has_out_what_is_left_of_it() {
        let mut dens = Dens::default();
        let (site, nest, groups) = out(&mut dens, 0, 7);
        let out = |dens: &Dens| dens.den_on(site).unwrap().out;
        let whole = out(&dens);

        dens.ended(groups[1]);
        assert_eq!(out(&dens), Out { groups: [Some(groups[0]), None, None, None], ..whole }, "its nest stands, and brings the group back");
        dens.died(groups[1], When(5));
        assert!(dens.broken((0, 0)).is_none(), "a creature dead, its nest stands");

        dens.ended(groups[0]);
        assert_eq!(out(&dens), Out::default(), "abandoned, it stands with nothing out");
        assert!(dens.broken((0, 0)).is_none());

        dens.site_mut((0, 0)).unwrap().den.as_mut().unwrap().out = whole;
        dens.died(nest, When(10_000));
        assert_eq!(dens.broken((0, 0)), Some(When(10_000)), "its nest broken, it is broken");
        assert_eq!(out(&dens), Out { nest: None, ..whole }, "and has what still lives of its pack out");
        dens.ended(groups[1]);
        dens.ended(groups[0]);
        assert_eq!(out(&dens), Out::default());
        assert!(!dens.stands_within(site, 5), "and stands no more");
        assert_eq!(dens.take_changed_nests(), vec![(0, 0)]);
    }

    /// A broken nest's landing is any herd's until it is due, and then its own
    /// again. It is raised where it lies on an island no one is near, and on
    /// one whose herds are out only by those who come to it; killed, they put
    /// it off by its whole time.
    #[test]
    fn a_broken_nest_is_raised_in_its_time() {
        let (hubs, settings) = (Hubs::new((100_000, 0)), Settings::default());
        let (broke, lies) = (When(1_000_000), settings.lasts(Setting::NestReturn));
        let mut dens = Dens::default();
        for (q, from) in [(0, 10), (500, 20)] {
            let (_, nest, _) = out(&mut dens, q, from);
            assert!(dens.holds((q, 0), broke, &settings), "one that stands holds its landing");
            dens.died(nest, broke);
        }
        let near = |island: Tile| island == (500, 0);
        let early = broke + lies - Duration::from_secs(1);
        dens.grow(early, &hubs, &settings, near);
        for q in [0, 500] {
            assert!(dens.broken((q, 0)).is_some() && !dens.holds((q, 0), early, &settings) && !dens.wants_raising((q, 0), early, &settings));
        }

        let due = broke + lies;
        dens.grow(due, &hubs, &settings, near);
        assert!(dens.broken((0, 0)).is_none());
        assert!(dens.broken((500, 0)).is_some() && dens.holds((500, 0), due, &settings) && dens.wants_raising((500, 0), due, &settings));

        dens.put_off((500, 0), due);
        assert!(!dens.wants_raising((500, 0), due + lies - Duration::from_secs(1), &settings) && dens.wants_raising((500, 0), due + lies, &settings));
        let (last, by) = (dens.den_on(Qrz { q: 500, r: 0, z: 0 }).unwrap().out.groups, Entity::from_raw_u32(90).unwrap());
        assert_eq!(dens.raise((500, 0), Some(by)), Some(Qrz { q: 500, r: 0, z: 0 }));
        let groups = dens.den_on(Qrz { q: 500, r: 0, z: 0 }).unwrap().out.groups;
        assert_eq!((dens.broken((500, 0)), groups), (None, [Some(by), last[1], last[0], None]), "those who raised it are the first of its pack, and what was left of the last one stays");
    }

    /// No nest is raised on quiet ground, however long it waits.
    #[test]
    fn no_nest_is_raised_on_quiet_ground() {
        let mut hubs = Hubs::new((100_000, 0));
        let mut dens = Dens::default();
        let (site, nest, _) = out(&mut dens, 0, 10);
        let (far, far_nest, _) = out(&mut dens, 4_500, 20);
        hubs.founded((site.q, site.r));
        assert!(hubs.quiet((site.q, site.r)) && !hubs.quiet((far.q, far.r)));
        dens.died(nest, When(0));
        dens.died(far_nest, When(0));
        dens.grow(When(0) + DAY * 400, &hubs, &Settings::default(), |_| false);
        assert!(dens.broken((0, 0)).is_some(), "a hub holds its ground");
        assert!(dens.broken((4_500, 0)).is_none());
    }

    /// Every piece of every den, at every seed and turn, stands on ground
    /// its den clears.
    #[test]
    fn a_dens_clearing_holds_every_piece() {
        use qrz::Convert;
        let map = Map::new(qrz::Map::new(common::grid::HEX_RADIUS, 0.8));
        let at = Qrz { q: 5, r: -3, z: 2 };
        for archetype in EnemyArchetype::ALL {
            for seed in 0..3 {
                for yaw in [0.0, 1.3, 4.0] {
                    let look = DenLook { archetype, seed, yaw, cleared: false };
                    let cleared: std::collections::HashSet<(i32, i32)> =
                        cleared_ground(at, &look).filter(|&(_, ring)| ring <= look.clearing()).map(|(t, _)| (t.q, t.r)).collect();
                    let centre = map.convert(Qrz { z: 0, ..at });
                    for piece in look.pieces() {
                        let [x, z] = piece.placed(yaw);
                        let tile = map.convert(centre + Vec3::new(x, 0.0, z));
                        assert!(cleared.contains(&(tile.q, tile.r)), "{archetype:?} {seed} {yaw}: a piece stands outside its clearing");
                    }
                }
            }
        }
    }

    /// What players left on a den's ground outlasts its clearing and its
    /// going: the wood comes back round it, and not where it lies.
    #[test]
    fn what_lies_on_a_dens_ground_stays() {
        use common::{building::{Construct, Kind}, gathering::Material, Content, Cover};
        let hide = Content::Pile(Material::Hide);
        let piled = |cover: Cover, k: usize| common::gathering::left(cover, k, Material::Hide);
        let stood = piled(Cover::NONE.with(0, Content::Pine).with(1, Content::Deciduous).with_boulder(0).with_boulder(5), 6);

        let left = cleared_cover(stood, (3, 4), 0, 4);
        assert_eq!(left, piled(Cover::NONE, 6), "all that is the world's goes, and the pile stays");
        assert_eq!(cleared_cover(left, (3, 4), 0, 4), left, "cleared again, as after a restart, it is as it was");
        assert_eq!(laid_back(left, stood, left), stood);

        let now = piled(left, 1);
        let back = laid_back(now, stood, left);
        assert_eq!((back.content(1), back.growth(1), back.boulder(0), back.boulder(5)), (hide, Content::Deciduous, true, true), "no tree comes back over a pile laid since");
        let hearth = Construct { kind: Kind::Hearth, of: Material::Limestone }.raised(Cover::NONE).unwrap();
        assert_eq!(laid_back(hearth, stood, left), hearth, "nor anything over a hearth");
    }

    #[test]
    fn a_den_stands_on_the_nearest_dry_ground_to_its_site() {
        let map = Map::new(qrz::Map::new(1.0, 0.8));
        for q in -3..=3 {
            map.insert(Qrz { q, r: 0, z: 0 }, Default::default());
        }
        for q in -3..=1 {
            map.set_water(Qrz { q, r: 0, z: 0 }, Some(1));
        }
        let loud = |_| false;
        assert_eq!(dry_ground_near(&map, Qrz { q: -2, r: 0, z: 0 }, &[], loud), Some(Qrz { q: 2, r: 0, z: 1 }), "a site under water stands its den on the shore");
        assert_eq!(dry_ground_near(&map, Qrz { q: 3, r: 0, z: 0 }, &[], loud), Some(Qrz { q: 3, r: 0, z: 1 }), "a dry site stands it on the site");
        assert_eq!(dry_ground_near(&map, Qrz { q: 40, r: 40, z: 0 }, &[], loud), None, "where nothing is materialized, nowhere");
        assert_eq!(dry_ground_near(&map, Qrz { q: 3, r: 0, z: 0 }, &[Qrz { q: 2, r: 0, z: 1 }], loud), None, "and never on another den");
        assert_eq!(dry_ground_near(&map, Qrz { q: -2, r: 0, z: 0 }, &[], |tile: Qrz| tile.q == 2), Some(Qrz { q: 3, r: 0, z: 1 }), "nor on quiet ground");
    }
}
