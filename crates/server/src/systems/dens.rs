//! Dens: where creatures live, as the server puts them and players leave
//! them.
//!
//! A den may stand anywhere, and the world knows nothing of one. The server
//! puts a few on each island, on the narrowest of its landings ([`sited`]):
//! the island is their colony, whose sites are all known from the first of
//! them on ([`Dens::settle`]), and what dens on one is by the ground there,
//! told as its chunk is generated ([`Dens::found`]). A nest stands on every
//! site unless it was broken: the country is full where no one has been,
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
//! its pack still lives the last of it. A broken nest is raised again while
//! any nest of its colony stands, one each `Setting::NestReturn`; a colony
//! with none standing is dead until a colony beside it has stood for
//! `Setting::ColonyReturn`, and then one of its nests is raised from there
//! ([`Dens::grow`]). Both go by the calendar, seen or not, so cleared
//! country heals inward from its edge.
//!
//! A nest's creatures are at the level of the country where it stands
//! (`Hubs::level`), read as they are made: a hub's push lowers them as the
//! country gives way to it. On quiet ground (`Hubs::quiet`) no nest stands
//! and no group has its post, and no site there raises a nest.
//!
//! A den outlives the server where it stands (`at`), and a colony which of
//! its nests are broken: whatever keeps the world is told of each that
//! changes ([`Dens::take_changed`], [`Dens::take_changed_colonies`]) and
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

use std::{collections::HashMap, time::Duration};

use bevy::prelude::*;
use qrz::{Qrz, DIRECTIONS};
use serde::{Deserialize, Serialize};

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
    systems::{gathering::Ground, places::Places},
};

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

/// How many creatures a group holds when whole
pub const GROUP: u8 = 2;

/// How far from its nest a group past the first stands, in tiles
pub const GROUP_REACH: i32 = 9;

/// How far a den's creature takes a target from, in tiles: nearer than
/// its groups' posts stand apart, so two creatures strolled apart are
/// pulled one at a time
pub const NOTICE: u32 = 7;

/// How many levels below its nest's a den's pack stands
pub const PACK_BELOW: u8 = 3;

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

/// Every colony with ground near the tile `(q, r)`, each with the tiles
/// its sites are on.
pub fn colonies_about(islands: &Islands, (q, r): (i32, i32)) -> Vec<((i32, i32), Vec<(i32, i32)>)> {
    islands.cells_about(q, r, 1).into_iter().filter_map(|cell| Some((cell, sited(&islands.cloud(cell)?)))).collect()
}

/// What a chunk says of dens as it is generated: the colonies about it,
/// each with the tiles its sites are on, and what the ground is at each
/// site on the chunk's own.
#[derive(Default)]
pub struct Found {
    pub colonies: Vec<((i32, i32), Vec<(i32, i32)>)>,
    pub grounds: Vec<((i32, i32), Habitat)>,
}

impl Found {
    pub fn on(chunk: ChunkId, islands: &Islands) -> Self {
        let tiles: Vec<(i32, i32)> = common_bevy::chunk::chunk_tiles(chunk).collect();
        let colonies = colonies_about(islands, tiles[0]);
        let grounds = colonies.iter().flat_map(|(_, sites)| sites).filter(|site| tiles.contains(site)).map(|&(q, r)| ((q, r), islands.habitat_at(q, r))).collect();
        Self { colonies, grounds }
    }
}

/// Which den site one is: the island it is on, which is its colony, and
/// which of that island's it is. The colonies beside one are the six a
/// step of one from its number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SiteId {
    pub colony: (i32, i32),
    pub nth: u8,
}

/// A den site, and the den on it, if one has come out there.
#[derive(Clone, Debug)]
pub struct Site {
    /// Its column, at no height
    pub tile: Qrz,
    pub id: SiteId,
    /// What its ground is, once that is generated; no den comes out on it
    /// before
    pub habitat: Option<Habitat>,
    pub den: Option<Den>,
}

/// A den: the nest on a site and the pack that lives in it, and where it
/// stands. Whether its nest stands or is broken is its colony's to say
/// ([`Dens::broken`]).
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

/// A colony some of whose nests are broken, or were of late: the nests of
/// one island. One with every nest standing since the world was made is
/// kept nowhere.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Colony {
    /// Every site it has: which of them each is, and its tile
    pub sites: Vec<(u8, i32, i32)>,
    /// Which of its sites hold a broken nest
    pub broken: Vec<u8>,
    /// When it last changed, a nest broken or raised, on the calendar
    pub since: When,
    /// When it last had a nest raised with none standing; none where it
    /// never lay dead
    #[serde(default)]
    pub revived: Option<When>,
}

impl Colony {
    fn whole(sites: Vec<(u8, i32, i32)>, now: When) -> Self {
        Colony { sites, broken: Vec::new(), since: now, revived: None }
    }

    /// Whether any of its nests stands.
    pub fn alive(&self) -> bool {
        self.broken.len() < self.sites.len()
    }

    fn is_broken(&self, nth: u8) -> bool {
        self.broken.contains(&nth)
    }

    /// Breaks its `nth` nest at `now`; whether it stood.
    fn breaks(&mut self, nth: u8, now: When) -> bool {
        let stood = !self.is_broken(nth);
        if stood {
            self.broken.push(nth);
            self.since = now;
        }
        stood
    }

    /// Raises every nest due by `now`, where `beside` is the moment the
    /// first of the colonies beside it to stand has stood from, none
    /// where none stands, and `quiet` says whether a tile takes no nest.
    /// Each is raised at the moment it fell due, so a colony found again
    /// after any while is where it would have been. Whether any was.
    fn grows(&mut self, now: When, beside: Option<When>, settings: &Settings, quiet: impl Fn((i32, i32)) -> bool) -> bool {
        let mut grew = false;
        loop {
            let due = match (self.alive(), beside) {
                (true, _) => self.since + settings.lasts(Setting::NestReturn),
                (false, Some(beside)) => self.since.max(beside) + settings.lasts(Setting::ColonyReturn),
                (false, None) => break,
            };
            let takes = |nth: u8| self.sites.iter().any(|&(site, q, r)| site == nth && !quiet((q, r)));
            let Some(next) = self.broken.iter().position(|&nth| takes(nth)).filter(|_| now >= due) else { break };
            if !self.alive() {
                self.revived = Some(due);
            }
            self.broken.remove(next);
            self.since = due;
            grew = true;
        }
        grew
    }

    /// Whether nothing of it need be kept at `now`: every nest stands,
    /// and it has stood long enough to be to the colonies beside it as
    /// one that never fell.
    fn settled(&self, now: When, settings: &Settings) -> bool {
        self.broken.is_empty() && self.revived.is_none_or(|revived| now >= revived + settings.lasts(Setting::ColonyReturn))
    }
}

/// Every den site of the islands settled, by the chunk it lies in, with
/// the dens on them; and every colony that is not whole, wherever it is.
#[derive(Resource, Default)]
pub struct Dens {
    sites: HashMap<ChunkId, Vec<Site>>,
    /// The sites of each colony settled: which of it each is, and its tile.
    settled: HashMap<(i32, i32), Vec<(u8, i32, i32)>>,
    colonies: HashMap<(i32, i32), Colony>,
    /// Sites whose den came to stand somewhere or went since the last
    /// [`Dens::take_changed`].
    changed: Vec<Qrz>,
    /// Colonies that changed since the last [`Dens::take_changed_colonies`].
    changed_colonies: Vec<(i32, i32)>,
}

impl Dens {
    /// Has `colony` hold the sites on `tiles`, all it has; one settled
    /// already keeps its own, dens and all.
    pub fn settle(&mut self, colony: (i32, i32), tiles: &[(i32, i32)]) {
        if self.settled.contains_key(&colony) {
            return;
        }
        let numbered = || tiles.iter().enumerate().map(|(nth, &(q, r))| (nth as u8, q, r));
        self.settled.insert(colony, numbered().collect());
        for (nth, q, r) in numbered() {
            let tile = Qrz { q, r, z: 0 };
            self.sites.entry(loc_to_chunk(tile)).or_default().push(Site { tile, id: SiteId { colony, nth }, habitat: None, den: None });
        }
    }

    fn site_mut(&mut self, (q, r): (i32, i32)) -> Option<&mut Site> {
        let tile = Qrz { q, r, z: 0 };
        self.sites.get_mut(&loc_to_chunk(tile))?.iter_mut().find(|site| site.tile == tile)
    }

    /// Notes what a chunk generated says of dens: one may come out from
    /// here on at each site whose ground it told.
    pub fn found(&mut self, found: Found) {
        for (colony, tiles) in &found.colonies {
            self.settle(*colony, tiles);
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

    /// Lays `colony`, kept from an earlier run, as colony `id`.
    pub fn recall_colony(&mut self, id: (i32, i32), colony: Colony) {
        self.colonies.insert(id, colony);
    }

    /// The sites whose den changed since the last call: came to stand
    /// somewhere, or went.
    pub fn take_changed(&mut self) -> Vec<Qrz> {
        std::mem::take(&mut self.changed)
    }

    /// The colonies that changed since the last call.
    pub fn take_changed_colonies(&mut self) -> Vec<(i32, i32)> {
        std::mem::take(&mut self.changed_colonies)
    }

    /// Colony `id` as it is kept; none where every nest of it stands as
    /// the world made it.
    pub fn colony(&self, id: (i32, i32)) -> Option<&Colony> {
        self.colonies.get(&id)
    }

    /// Whether the nest on site `id` is broken.
    pub fn broken(&self, id: SiteId) -> bool {
        self.colonies.get(&id.colony).is_some_and(|colony| colony.is_broken(id.nth))
    }

    /// Whether a den's nest stands within `reach` tiles of `tile`.
    pub fn stands_within(&self, tile: Qrz, reach: i32) -> bool {
        self.sites.values().flatten().any(|site| {
            site.den.is_some_and(|den| den.at.unwrap_or(site.tile).flat_distance(&tile) <= reach) && !self.broken(site.id)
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
        let id = site.id;
        if let Some(den) = site.den.as_mut() {
            (den.out.nest, den.out.refill) = (None, None);
        }
        let colony = self.colonies.entry(id.colony).or_insert_with(|| Colony::whole(self.settled.get(&id.colony).cloned().unwrap_or_default(), now));
        if colony.breaks(id.nth, now) {
            self.changed_colonies.push(id.colony);
        }
    }

    /// Raises every broken nest due by `now`, and forgets each colony
    /// whole again for long enough: a colony's own by its standing nests,
    /// a dead one's from the first colony beside it to stand, the six a
    /// step from its own number, one never broken having stood for ever.
    /// No nest is raised on a tile `hubs` keeps quiet.
    pub fn grow(&mut self, now: When, hubs: &Hubs, settings: &Settings) {
        let mut ids: Vec<(i32, i32)> = self.colonies.keys().copied().collect();
        ids.sort_unstable();
        for id in ids {
            let beside = DIRECTIONS
                .iter()
                .filter_map(|step| match self.colonies.get(&(id.0 + step.q, id.1 + step.r)) {
                    None => Some(When(0)),
                    Some(colony) => colony.alive().then(|| colony.revived.unwrap_or(When(0))),
                })
                .min();
            let colony = self.colonies.get_mut(&id).expect("it is one of the colonies kept");
            let grew = colony.grows(now, beside, settings, |tile| hubs.quiet(tile));
            if colony.settled(now, settings) {
                self.colonies.remove(&id);
            }
            if grew || !self.colonies.contains_key(&id) {
                self.changed_colonies.push(id);
            }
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
/// were broken, and each [`TEND`] raises the broken nests that are due,
/// takes the den off every site near a player that has come to lie on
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
    mut next: Local<Moment>,
    mut commands: Commands,
) {
    let now = Moment::ZERO + time.elapsed();
    // What is kept of a colony, when it last changed, is the calendar's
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
    dens.grow(when, &hubs, &settings);

    let Dens { sites, settled, colonies, changed, changed_colonies } = &mut *dens;
    let mut taken: Vec<Qrz> = sites.values().flatten().filter_map(|site| site.den?.at).collect();
    let mut quieted: Vec<Entity> = Vec::new();
    let map = &*map;
    let quiet = |tile: Qrz| hubs.quiet((tile.q, tile.r));

    for &player in lobby.right_values() {
        let Ok(loc) = players.get(player) else { continue };
        for chunk in calculate_visible_chunks(loc_to_chunk(**loc), PLACE_CHUNKS) {
            let Some(sites) = sites.get_mut(&chunk) else { continue };
            for site in sites.iter_mut().filter(|site| site.tile.flat_distance(loc) <= PLACE_RANGE) {
                let Some(habitat) = site.habitat else { continue };
                let id = site.id;
                if quiet(site.tile) || site.den.and_then(|den| den.at).is_some_and(quiet) {
                    if let Some(den) = site.den.take() {
                        info!("den gone from quiet ground at ({}, {})", site.tile.q, site.tile.r);
                        quieted.extend(den.out.groups.iter().flatten());
                        changed.push(site.tile);
                    }
                    if colonies.entry(id.colony).or_insert_with(|| Colony::whole(settled.get(&id.colony).cloned().unwrap_or_default(), when)).breaks(id.nth, when) {
                        changed_colonies.push(id.colony);
                    }
                    continue;
                }
                if let Some(den) = &mut site.den {
                    quieted.extend(den.out.groups.iter_mut().filter_map(|group| group.take_if(|group| engagements.get(*group).is_ok_and(|(post, _)| quiet(**post)))));
                }
                if colonies.get(&id.colony).is_some_and(|colony| colony.is_broken(id.nth)) {
                    continue;
                }
                let den = site.den.get_or_insert_with(|| Den {
                    archetype: EnemyArchetype::denning_on(habitat),
                    // Rolled by the site, so a seed packs the same dens
                    groups: GROUPS.0 + dice.roll(("pack", site.tile)).pick((GROUPS.1 - GROUPS.0 + 1) as usize) as u8,
                    at: None,
                    out: Out::default(),
                });
                // A member on a tile the map does not hold yet stands level
                // with its post.
                let elevation = |post: Qrz| move |q: i32, r: i32| map.get_by_qr(q, r).map_or(post.z - 1, |(floor, _)| floor.z);
                // An engagement with no member left is on its way out
                let held = |group: Option<Entity>| group.filter(|&group| engagements.get(group).is_ok_and(|(_, members)| members.is_some()));
                let mut out = den.out;
                if let (Some(nest), Some(at)) = (out.nest, den.at) {
                    let below = hubs.level((at.q, at.r)).saturating_sub(PACK_BELOW);
                    let living = |group: Option<Entity>| {
                        group.and_then(|group| engagements.get(group).ok()).map_or(0, |(_, members)| members.map_or(0, |members| members.all().filter(|&member| member != nest).count()))
                    };
                    let short = (0..den.groups as usize).find(|&group| living(out.groups[group]) < GROUP as usize);
                    out.refill = match (short, out.refill) {
                        (None, _) => None,
                        (Some(_), None) => Some(now),
                        (Some(group), Some(began)) if now.since(began) >= settings.lasts(Setting::PackReturn) => {
                            let post = post(map, site.tile, at, group, den.groups, quiet);
                            match held(out.groups[group]) {
                                Some(held) => {
                                    combat::engagement::spawn_member(&tuning, held, post, living(Some(held)), ActorIdentity::Npc(den.archetype), Side::WILD, below, NOTICE, elevation(post), &mut commands, &time);
                                }
                                None => {
                                    out.groups[group] = Some(combat::engagement::spawn_engagement(&tuning, post, ActorIdentity::Npc(den.archetype), Side::WILD, below, NOTICE, 1, elevation(post), &mut commands, &time));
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
                let below = level.saturating_sub(PACK_BELOW);
                info!("den of {} groups of {:?} at level {level} on {habitat:?} ground at ({}, {})", den.groups, den.archetype, at.q, at.r);
                den.at = Some(at);
                // What still lives of its pack stands on in it
                for group in 0..den.groups as usize {
                    if held(out.groups[group]).is_none() {
                        let post = post(map, site.tile, at, group, den.groups, quiet);
                        out.groups[group] = Some(combat::engagement::spawn_engagement(&tuning, post, ActorIdentity::Npc(den.archetype), Side::WILD, below, NOTICE, GROUP, elevation(post), &mut commands, &time));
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
    let now: HashMap<Qrz, DenLook> = dens.sites.values().flatten().filter_map(|site| shown(site, dens.broken(site.id))).collect();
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

    fn id(colony: (i32, i32), nth: u8) -> SiteId {
        SiteId { colony, nth }
    }

    /// A den out in the world on the `nth` of the `of` sites of `colony`,
    /// its nest and the engagements of its two groups.
    fn out(dens: &mut Dens, colony: (i32, i32), nth: u8, of: u8, from: u32) -> (Qrz, Entity, [Entity; 2]) {
        let tiles: Vec<(i32, i32)> = (0..of as i32).map(|nth| (colony.0 * 500 + nth * 30, colony.1 * 500)).collect();
        let (q, r) = tiles[nth as usize];
        let site = Qrz { q, r, z: 0 };
        let (nest, groups) = (Entity::from_raw_u32(from).unwrap(), [Entity::from_raw_u32(from + 1).unwrap(), Entity::from_raw_u32(from + 2).unwrap()]);
        dens.settle(colony, &tiles);
        dens.site_mut((q, r)).unwrap().den = Some(Den {
            archetype: EnemyArchetype::Berserker,
            groups: 2,
            at: Some(site),
            out: Out { nest: Some(nest), groups: [Some(groups[0]), Some(groups[1]), None, None], refill: None },
        });
        (site, nest, groups)
    }

    #[test]
    fn a_den_has_out_what_is_left_of_it() {
        let mut dens = Dens::default();
        let (site, nest, groups) = out(&mut dens, (0, 0), 0, 2, 7);
        let out = |dens: &Dens| dens.den_on(site).unwrap().out;
        let whole = out(&dens);

        dens.ended(groups[1]);
        assert_eq!(out(&dens), Out { groups: [Some(groups[0]), None, None, None], ..whole }, "its nest stands, and brings the group back");
        dens.died(groups[1], When(5));
        assert!(!dens.broken(id((0, 0), 0)), "a creature dead, its nest stands");

        dens.ended(groups[0]);
        assert_eq!(out(&dens), Out::default(), "abandoned, it stands with nothing out");
        assert!(!dens.broken(id((0, 0), 0)));

        dens.site_mut((site.q, site.r)).unwrap().den.as_mut().unwrap().out = whole;
        dens.died(nest, When(10_000));
        assert!(dens.broken(id((0, 0), 0)), "its nest broken, it is broken");
        assert_eq!(out(&dens), Out { nest: None, ..whole }, "and has what still lives of its pack out");
        dens.ended(groups[1]);
        dens.ended(groups[0]);
        assert_eq!(out(&dens), Out::default());
        assert!(!dens.stands_within(site, 5), "and stands no more");
        assert_eq!(dens.take_changed_colonies(), vec![(0, 0)]);
    }

    /// A colony raises its broken nests again while one stands, a dead
    /// one only from a colony standing beside it and far more slowly, and
    /// cleared country heals from its edge inward.
    #[test]
    fn a_colony_regrows_from_its_own_and_a_dead_one_from_beside_it() {
        let (hubs, settings) = (Hubs::new((100_000, 0)), Settings::default());
        let (regrow, spread) = (settings.lasts(Setting::NestReturn), settings.lasts(Setting::ColonyReturn));
        let broke = When(1_000_000);
        let mut dens = Dens::default();
        // One nest of two broken at (0, 0); (1, 0) and (2, 0) dead, each
        // of one nest; every colony round them whole
        for (colony, nth, of, from) in [((0, 0), 0, 2, 10), ((1, 0), 0, 1, 20), ((2, 0), 0, 1, 30)] {
            let (_, nest, _) = out(&mut dens, colony, nth, of, from);
            dens.died(nest, broke);
        }
        // Walled in: the colonies beside the dead two are dead as well, but for each other and (0, 0)
        for (colony, from) in [((2, -1), 40), ((3, -1), 50), ((3, 0), 60), ((2, 1), 70), ((1, 1), 80), ((0, 1), 90), ((1, -1), 100)] {
            let (_, nest, _) = out(&mut dens, colony, 0, 1, from);
            dens.died(nest, broke);
        }
        let broken = |dens: &Dens, colony| dens.broken(id(colony, 0));

        dens.grow(broke + regrow - Duration::from_secs(1), &hubs, &settings);
        assert!(dens.broken(id((0, 0), 0)), "not before its time");
        dens.grow(broke + regrow, &hubs, &settings);
        assert!(!dens.broken(id((0, 0), 0)), "a colony with a nest standing raises its broken one");
        assert!(broken(&dens, (1, 0)) && broken(&dens, (2, 0)), "a dead one waits far longer");

        dens.grow(broke + spread, &hubs, &settings);
        assert!(!broken(&dens, (1, 0)), "then a nest is raised from the colony standing beside it");
        assert!(broken(&dens, (2, 0)), "and the one past it waits on that one");
        dens.grow(broke + spread + spread - Duration::from_secs(1), &hubs, &settings);
        assert!(broken(&dens, (2, 0)));
        // Found again long after, it is where it would have been
        for _ in 0..4 {
            dens.grow(broke + spread * 40, &hubs, &settings);
        }
        assert!(!broken(&dens, (2, 0)) && !broken(&dens, (3, 0)));
        assert_eq!(dens.colony((2, 0)), None, "whole for long enough, nothing of it is kept");
    }

    /// No nest is raised on quiet ground, however long it waits.
    #[test]
    fn no_nest_is_raised_on_quiet_ground() {
        let mut hubs = Hubs::new((100_000, 0));
        let mut dens = Dens::default();
        let (site, nest, _) = out(&mut dens, (0, 0), 0, 2, 10);
        let (far, far_nest, _) = out(&mut dens, (9, 9), 0, 2, 20);
        hubs.founded((site.q, site.r));
        assert!(hubs.quiet((site.q, site.r)) && !hubs.quiet((far.q, far.r)));
        dens.died(nest, When(0));
        dens.died(far_nest, When(0));
        dens.grow(When(0) + DAY * 400, &hubs, &Settings::default());
        assert!(dens.broken(id((0, 0), 0)), "a hub holds its ground");
        assert!(!dens.broken(id((9, 9), 0)));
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
