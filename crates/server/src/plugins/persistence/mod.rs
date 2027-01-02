//! Keeps the changed world, its dens and its characters past the server, in the
//! PostgreSQL at `DATABASE_URL`, or the local one ([`LOCAL`]) where that is
//! unset. The rest of the server never learns how: kept changes are
//! recalled into [`WorldChanges`], [`Piles`] and [`Dens`], and kept
//! characters into [`Characters`], as they are asked after, and what players change is
//! written behind play.
//!
//! One server writes a chunk at a time, and one an account. Recalling a
//! chunk to build claims it, as recalling a player's character claims its
//! account, raising its ownership number. A write is one transaction
//! carrying everything changed since the last, and one naming a number
//! since raised is refused whole.
//!
//! A write is due the frame a tile changes ([`TileChanged`]), a bag
//! changes or an item moves, and waits on the disk; anything else waits
//! for `Setting::SaveInterval`. Each move of an item the game announces ([`Moved`]) is
//! appended to the ledger in the write that carries its holders.
//!
//! Everything kept is known by a number given it once ([`stored`]), so a
//! build that renames a thing still reads it. What a build has no number
//! for stays in the store: [`Keeper`] holds it beside the character or the
//! pile it was kept with, and writes it back with them.
//!
//! Every time kept is a moment of the calendar (`systems::When`), and the
//! calendar as an admin left it is kept with them, so a server that
//! starts reads each on the calendar it was kept on. No clock is
//! translated here, and no moment of the game clock reaches the store.
//!
//! An admin may roll the whole world back to an earlier moment
//! ([`roll_back`]): the store undoes every change it journaled since, the
//! calendar goes back as far, and the server, whose memory is then of a
//! world that is gone, writes nothing more and stops, to be started
//! again.
//!
//! No system waits on the store: every query is a task on the IO pool,
//! polled each frame, so a slow store delays recalls and writes and never
//! the simulation.

mod camp;
mod character;
mod den;
mod hub;
mod ledger;
mod store;
mod stored;

use std::collections::{HashMap, HashSet};

use bevy::{
    prelude::*,
    tasks::{block_on, futures_lite::future::poll_once, IoTaskPool, Task},
};
use common::{adjustment::Adjustment, network::Identity};
use common_bevy::{
    chunk::{loc_to_chunk, ChunkId},
    hubs::Hubs,
    components::{
        equipment::{Equipment, Inventory},
        heading::Heading,
        loadout::Loadout,
        status::Status,
        Experience, Mounts,
        look::Look,
        name::CharacterName,
        ActorAttributes, Home, Lives, Loc,
    },
    moment::Moment,
    settings::{Setting, Settings},
    systems::{When, EARLIEST},
};
use qrz::Qrz;

use crate::{
    resources::islands::Islands,
    systems::{
        adjustments::{Adjustments, Asked},
        building::Constructs,
        characters::{Admins, Character, Characters},
        charts::Charts,
        dens::Dens,
        economy::Moved,
        gathering::{Joins, Piles, TileChanged, WorldChanges},
        haul::Depots,
        settlers::Camps,
    },
};
use character::Dormant;
use store::{Batch, Entered, PileKey, Recalled, Refused, Store, Told};

use common::settings::{store_url as url, LOCAL_STORE as LOCAL};

/// Every setting kept and who the admins are, as the store tells of a
/// change to either (`Store::hear`), and the task hearing it.
#[derive(Resource)]
struct Heard(std::sync::Mutex<std::sync::mpsc::Receiver<Told>>, #[allow(dead_code)] Task<()>);

pub struct PersistencePlugin;

impl Plugin for PersistencePlugin {
    fn build(&self, app: &mut App) {
        let url = url();
        let store = block_on(Store::open(&url)).unwrap_or_else(|e| {
            panic!("the store will not open: {e}\nThe server keeps to the PostgreSQL at DATABASE_URL, or to {LOCAL} where that is unset; AGENTS.md says how that one is made.")
        });
        info!("keeping the changed world and its characters in the store");
        // Before anything is built, so a cold setting is read as kept by
        // whatever starts after
        let mut settings = Settings::default();
        for (id, value) in block_on(store.settings()).unwrap_or_else(|e| panic!("the store's settings cannot be read: {e}")) {
            match Setting::of(id) {
                Some(setting) => {
                    settings.set(setting, value);
                    info!("store: {} is {}", setting.name(), settings.get(setting));
                }
                None => warn!("store: this build has no setting {id}; it stays kept at {value}"),
            }
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let hearing = store.clone();
        let hearing = IoTaskPool::get().spawn(async move {
            if let Err(e) = hearing.hear(tx).await {
                error!("store: no longer listening, so a setting changed or an admin made goes unheard until the server starts again: {e}");
            }
        });
        app.init_resource::<Admins>()
            .init_resource::<Adjustments>()
            .insert_resource(settings)
            .insert_resource(Heard(std::sync::Mutex::new(rx), hearing))
            .insert_resource(Keeper::new(store))
            .add_systems(Startup, keep.after(crate::systems::world::setup))
            .add_systems(Update, (heed, roll_back, ask, receive).chain())
            // Once the frame has made every change it makes
            .add_systems(Last, (note, flush, flush_at_exit).chain());
    }
}

/// A player's account as this server holds it.
#[derive(Clone, Copy)]
struct Held {
    account: i64,
    /// The ownership number the account was claimed with.
    epoch: i64,
    character: i64,
}

/// What a write in flight carries, to be written again should it fail.
struct Carried {
    tiles: Vec<Qrz>,
    dens: Vec<Qrz>,
    /// Each site whose nest broke or was raised.
    nests: Vec<(i32, i32)>,
    /// Each bridge, by the islands it joins.
    bridges: Vec<Joins>,
    /// Each camp, by its hearth.
    camps: Vec<(i32, i32)>,
    /// Each character, and its state as written.
    characters: Vec<(Identity, String)>,
    /// Each adjustment made, by its number, and whose it was.
    adjusted: Vec<(i64, Identity)>,
    /// Whether it says who is in the world.
    playing: bool,
    /// Each player whose home a plan moved, and where it lives now.
    homes: Vec<(Identity, (i32, i32))>,
    hubs: bool,
    calendar: bool,
    /// Each leaf a map charted, by the map's number and the chunk, and
    /// each map used up.
    leaves: Vec<(u32, ChunkId)>,
    spent: Vec<u32>,
    /// Each depot, by the tile its hub is known by.
    depots: Vec<(i32, i32)>,
    /// The economy interactions it appends to the ledger.
    moved: Vec<Moved>,
    economy: bool,
}

impl Carried {
    fn is_empty(&self) -> bool {
        self.tiles.is_empty() && self.dens.is_empty() && self.nests.is_empty() && self.bridges.is_empty() && self.camps.is_empty() && self.characters.is_empty() && self.adjusted.is_empty() && !self.playing && self.homes.is_empty() && !self.hubs && !self.calendar && self.leaves.is_empty() && self.spent.is_empty() && self.depots.is_empty() && self.moved.is_empty()
    }
}

/// The store and what this server knows of it.
#[derive(Resource)]
struct Keeper {
    store: Store,
    /// The ownership number each chunk this server holds was claimed with.
    epochs: HashMap<ChunkId, i64>,
    /// The accounts this server holds.
    accounts: HashMap<Identity, Held>,
    /// Tiles players changed since the last write.
    dirty: HashSet<Qrz>,
    /// Den sites whose den changed since the last write.
    changed_dens: HashSet<Qrz>,
    /// Sites whose nest broke or was raised since the last write.
    changed_nests: HashSet<(i32, i32)>,
    /// Bridges built on since the last write.
    changed_bridges: HashSet<Joins>,
    /// Hearths whose camp changed since the last write.
    changed_camps: HashSet<(i32, i32)>,
    /// What each camp holds that this build cannot play.
    camped: HashMap<(i32, i32), camp::Dormant>,
    /// Whether a hub changed since the last write.
    changed_hubs: bool,
    /// Players whose home a plan moved since the last write, and where
    /// each lives now, in the world or not.
    homes: Vec<(Identity, (i32, i32))>,
    /// The leaves maps charted since the last write, each by its map's
    /// number and its chunk, and the maps used up.
    charted: HashSet<(u32, ChunkId)>,
    spent: Vec<u32>,
    /// Hubs whose depot changed since the last write.
    changed_depots: HashSet<(i32, i32)>,
    /// What each depot holds that this build cannot play.
    deposited: HashMap<(i32, i32), Vec<serde_json::Value>>,
    /// The calendar's moment this frame.
    when: When,
    /// The calendar as the store holds it, how far from the wall clock
    /// and where held, and whether it has changed since the last write.
    calendar: (i64, Option<i64>),
    changed_calendar: bool,
    /// Whether the world was rolled back under this server: it writes
    /// nothing more.
    rolled: bool,
    /// Characters to write whenever the next write goes: one whose bag
    /// changed, one that left the world.
    changed: HashSet<Identity>,
    /// Characters that left the world and are held until written.
    leaving: HashSet<Identity>,
    /// Adjustments made since the last write, each by its number, and whose
    /// it was.
    adjusted: Vec<(i64, Identity)>,
    /// Whether a character entered the world or left it since the last write.
    changed_playing: bool,
    /// Players whose account another server claimed while they played
    /// here.
    claimed: Vec<Identity>,
    /// Each character's state as the store holds it.
    written: HashMap<Identity, String>,
    /// What each character holds that this build cannot play.
    dormant: HashMap<Identity, Dormant>,
    /// What lies in each pile's place that this build cannot play.
    lying: HashMap<PileKey, Vec<serde_json::Value>>,
    /// The economy interactions since the last write, oldest first.
    moved: Vec<Moved>,
    /// Whether a tile or a bag changed or an item moved since the last
    /// write: the next goes now.
    due: bool,
    recalls: Vec<(Vec<ChunkId>, Task<Result<Recalled, sqlx::Error>>)>,
    entering: Vec<(Identity, Task<Result<Entered, sqlx::Error>>)>,
    /// Names asked for, and whether each is its character's now; and those
    /// whose query failed, asked for again at the next flush.
    naming: Vec<(Identity, CharacterName, Task<Result<bool, sqlx::Error>>)>,
    unnamed: Vec<(Identity, CharacterName)>,
    /// The write in flight. One at a time, so writes land in the order
    /// they were made.
    write: Option<(Carried, Task<Result<Refused, sqlx::Error>>)>,
    /// Chunks and players whose query failed, asked again at the
    /// next flush.
    failed: (Vec<ChunkId>, Vec<Identity>),
    /// Players whose character the store holds and this build cannot
    /// read. They stay out, and their character stays as it is.
    unreadable: HashSet<Identity>,
    /// When it last wrote what waits on no item, or asked again after what
    /// failed.
    flushed: Moment,
}

/// A character in the world, and everything of it that is kept.
type Playing = (&'static Character, &'static Look, &'static Equipment, &'static Inventory, &'static ActorAttributes, &'static Loadout, (&'static Status, &'static Mounts, &'static Experience), &'static Loc, &'static Heading, Option<&'static Home>, Option<&'static Lives>);

impl Keeper {
    fn new(store: Store) -> Self {
        Self {
            store,
            epochs: HashMap::new(),
            accounts: HashMap::new(),
            dirty: HashSet::new(),
            changed_dens: HashSet::new(),
            changed_nests: HashSet::new(),
            changed_bridges: HashSet::new(),
            changed_camps: HashSet::new(),
            camped: HashMap::new(),
            changed_hubs: false,
            homes: Vec::new(),
            charted: HashSet::new(),
            spent: Vec::new(),
            changed_depots: HashSet::new(),
            deposited: HashMap::new(),
            when: When(0),
            calendar: (0, None),
            changed_calendar: false,
            rolled: false,
            changed: HashSet::new(),
            leaving: HashSet::new(),
            adjusted: Vec::new(),
            // No one is in the world of a server that starts, whoever was in
            // that of the last by its name
            changed_playing: true,
            claimed: Vec::new(),
            written: HashMap::new(),
            dormant: HashMap::new(),
            lying: HashMap::new(),
            moved: Vec::new(),
            due: false,
            recalls: Vec::new(),
            entering: Vec::new(),
            naming: Vec::new(),
            unnamed: Vec::new(),
            write: None,
            failed: default(),
            unreadable: HashSet::new(),
            flushed: Moment::ZERO,
        }
    }

    fn recall(&mut self, chunks: Vec<ChunkId>) {
        let store = self.store.clone();
        let asked = chunks.clone();
        self.recalls.push((chunks, IoTaskPool::get().spawn(async move { store.recall(&asked).await })));
    }

    /// Asks after `identity`'s character, which claims its account: a
    /// write, and none is made once the world is rolled back.
    fn enter(&mut self, identity: Identity) {
        if self.rolled {
            return;
        }
        let store = self.store.clone();
        let when = self.when.0 as i64;
        self.entering.push((identity, IoTaskPool::get().spawn(async move { store.enter(identity.provider(), &identity.name(), when).await })));
    }

    /// Asks that `identity`'s character, held here, be called `name`: a
    /// write, as [`Self::enter`] is.
    fn call(&mut self, identity: Identity, name: CharacterName) {
        let Some(&Held { account, epoch, character }) = self.accounts.get(&identity).filter(|_| !self.rolled) else { return };
        let store = self.store.clone();
        let when = self.when.0 as i64;
        self.naming.push((identity, name, IoTaskPool::get().spawn(async move { store.call((account, epoch, character), name.as_str(), &name.alike(), when).await })));
    }

    /// Whether `identity` is being asked after, or was and cannot be.
    fn asked(&self, identity: Identity) -> bool {
        self.entering.iter().any(|(entering, _)| *entering == identity) || self.failed.1.contains(&identity) || self.unreadable.contains(&identity)
    }

    /// Everything changed since the last write, under the number each
    /// tile's chunk and each character's account was claimed with, and
    /// what it carries. With `every`, every character in the world is
    /// looked at; without, only those marked changed. A character whose
    /// state is as the store holds it is not written.
    #[allow(clippy::too_many_arguments)]
    fn batch(&mut self, world: &World, playing: &Query<Playing>, known: &Characters, every: bool) -> (Carried, Batch) {
        let World { changes, piles, dens, constructs, hubs, camps, charts, depots } = world;
        let mut batch = Batch { economy: std::mem::take(&mut self.due), when: self.when.0 as i64, ..default() };
        let calendar_changed = std::mem::take(&mut self.changed_calendar);
        batch.calendar = calendar_changed.then_some(self.calendar);
        let hubs_changed = std::mem::take(&mut self.changed_hubs);
        if hubs_changed {
            batch.hubs = Some(hubs.kept());
        }
        let mut claimed = HashSet::new();
        let tiles: Vec<Qrz> = self.dirty.drain().collect();
        for &tile in &tiles {
            let (q, r) = (tile.q, tile.r);
            let chunk = loc_to_chunk(tile);
            let (Some(&epoch), Some(cover)) = (self.epochs.get(&chunk), changes.get(tile)) else {
                warn!("store: {tile:?} changed on chunk {chunk:?}, which this server does not hold");
                continue;
            };
            if claimed.insert(chunk) {
                batch.epochs.push((chunk, epoch));
            }
            batch.tiles.push((chunk, tile, cover));
            // A column's construct stands on its open ground, and is
            // written with that tile and no other of the column.
            if changes.open(tile) {
                batch.constructs.push((chunk, (q, r), constructs.on((q, r)).map(hub::built)));
            }
            for slot in 0..common::TILE_SLOTS as usize {
                let playable = piles.lies((tile, slot)).map(|(lot, since)| stored::lying(lot, since)).into_iter();
                let held: Vec<_> = playable.chain(self.lying.get(&(tile, slot)).into_iter().flatten().cloned()).collect();
                if !held.is_empty() {
                    batch.piles.push((chunk, (tile, slot), held));
                }
            }
        }

        let sites: Vec<Qrz> = self.changed_dens.drain().collect();
        for &site in &sites {
            let chunk = loc_to_chunk(site);
            let Some(&epoch) = self.epochs.get(&chunk) else {
                warn!("store: the den at ({}, {}) changed on chunk {chunk:?}, which this server does not hold", site.q, site.r);
                continue;
            };
            if claimed.insert(chunk) {
                batch.epochs.push((chunk, epoch));
            }
            batch.dens.push((chunk, (site.q, site.r), dens.den_on(site).and_then(|den| den::kept(&den))));
        }
        let nests: Vec<(i32, i32)> = self.changed_nests.drain().collect();
        batch.nests = nests.iter().map(|&site| (site, dens.broken(site).map(|since| since.0 as i64))).collect();
        let bridges: Vec<Joins> = self.changed_bridges.drain().collect();
        batch.bridges = bridges.iter().map(|&of| (of, changes.built(of))).map(|(of, built)| (of, [i32::from(built.towers), built.spans as i32])).collect();

        // What this build cannot play follows a hub taken in to the one that took it
        let camp = |key| hubs.of_hearth(key).and_then(|id| crate::systems::settlers::camp_of(hubs, camps, id));
        let gone: Vec<_> = self.camped.keys().copied().filter(|&key| camps.on(key).is_none()).filter_map(|key| Some((key, camp(key)?))).collect();
        for (from, to) in gone {
            let held = self.camped.remove(&from).expect("it was just found");
            self.camped.entry(to).or_default().join(held);
            self.changed_camps.extend([from, to]);
        }
        let hub = |key| hubs.of_hearth(key).map(|id| (id.0, id.1)).filter(|&hub| hub != key);
        let gone: Vec<_> = self.deposited.keys().filter_map(|&key| Some((key, hub(key)?))).collect();
        for (from, to) in gone {
            let held = self.deposited.remove(&from).expect("it was just found");
            self.deposited.entry(to).or_default().extend(held);
            self.changed_depots.extend([from, to]);
        }

        let hearths: Vec<(i32, i32)> = self.changed_camps.drain().collect();
        for &(q, r) in &hearths {
            let chunk = loc_to_chunk(Qrz { q, r, z: 0 });
            let Some(&epoch) = self.epochs.get(&chunk) else {
                warn!("store: the camp at ({q}, {r}) changed on chunk {chunk:?}, which this server does not hold");
                continue;
            };
            if claimed.insert(chunk) {
                batch.epochs.push((chunk, epoch));
            }
            let camp = camps.on((q, r)).map(|camp| camp::kept(camp, self.camped.get(&(q, r)).unwrap_or(&camp::Dormant::default())));
            if camp.is_none() {
                self.camped.remove(&(q, r));
            }
            batch.camps.push((chunk, (q, r), camp));
        }

        let leaves: Vec<(u32, ChunkId)> = self.charted.drain().collect();
        batch.leaves = leaves.iter().filter_map(|&(map, chunk)| Some((map as i64, chunk, charts.kept(map, chunk)?))).collect();
        let spent = std::mem::take(&mut self.spent);
        batch.spent = spent.iter().map(|&map| map as i64).collect();
        let hubs_left_at: Vec<(i32, i32)> = self.changed_depots.drain().collect();
        batch.depots = hubs_left_at
            .iter()
            .map(|&hub| {
                let held: Vec<_> = depots.on(hub).iter().copied().map(stored::owned).chain(self.deposited.get(&hub).into_iter().flatten().cloned()).collect();
                (hub, serde_json::to_string(&held).expect("stacks serialize"))
            })
            .collect();

        let mut changed = std::mem::take(&mut self.changed);
        let mut states: Vec<(Identity, String)> = Vec::new();
        let none = Dormant::default();
        for (&Character(identity), &look, equipment, inventory, attrs, loadout, (status, mounts, &experience), loc, heading, home, lives) in playing {
            if changed.remove(&identity) || every {
                let dormant = self.dormant.get(&identity).unwrap_or(&none);
                states.push((identity, character::state(Some(look), equipment, inventory, attrs, experience, loadout, status.second, mounts, **loc, *heading, home.map(|home| home.0), lives.map(|lives| lives.0), dormant)));
            }
        }
        // Those left are out of the world, as they left it
        for identity in changed {
            if let Some(kept) = known.as_left(identity) {
                states.push((identity, character::kept(kept, self.dormant.get(&identity).unwrap_or(&none))));
            }
        }
        let mut characters = Vec::new();
        for (identity, state) in states {
            let Some(&held) = self.accounts.get(&identity) else { continue };
            if self.written.get(&identity) == Some(&state) {
                continue;
            }
            if !batch.accounts.contains(&(held.account, held.epoch)) {
                batch.accounts.push((held.account, held.epoch));
            }
            batch.characters.push((held.character, state.clone()));
            characters.push((identity, state));
        }
        // One whose account was claimed elsewhere is that server's to make: what
        // this one made of it is lost
        let adjusted: Vec<(i64, Identity)> = std::mem::take(&mut self.adjusted).into_iter().filter(|(_, identity)| self.accounts.contains_key(identity)).collect();
        for (id, identity) in &adjusted {
            let held = self.accounts[identity];
            if !batch.accounts.contains(&(held.account, held.epoch)) {
                batch.accounts.push((held.account, held.epoch));
            }
            batch.adjusted.push(*id);
        }
        let playing_changed = std::mem::take(&mut self.changed_playing);
        batch.playing = playing_changed.then(|| playing.iter().filter_map(|(character, ..)| self.accounts.get(&character.0)).map(|held| held.account).collect());
        let homes = std::mem::take(&mut self.homes);
        batch.homes = homes.iter().map(|&(identity, home)| (identity.provider().to_owned(), identity.name(), home)).collect();
        let moved = std::mem::take(&mut self.moved);
        for moved in &moved {
            match ledger::entry(moved, |identity| self.accounts.get(&identity).map(|held| held.character)) {
                Some(entry) => batch.ledger.push(entry),
                None => error!("store: {moved:?} names a player whose account this server does not hold; the ledger lacks it"),
            }
        }
        (Carried { tiles, dens: sites, nests, bridges, camps: hearths, characters, adjusted, playing: playing_changed, homes, hubs: hubs_changed, calendar: calendar_changed, leaves, spent, depots: hubs_left_at, moved, economy: batch.economy }, batch)
    }

    /// The write carrying `carried` landed, was refused or failed.
    fn wrote(&mut self, carried: Carried, result: Result<Refused, sqlx::Error>, known: &mut Characters) {
        match result {
            Ok(refused) if refused.is_empty() => {
                debug!("store: wrote {} changed tiles, {} dens and {} characters", carried.tiles.len(), carried.dens.len(), carried.characters.len());
                self.written.extend(carried.characters);
            }
            Ok(refused) => {
                for chunk in refused.chunks {
                    error!("store: chunk {chunk:?} was claimed by another server; changes this one made there are lost");
                    self.epochs.remove(&chunk);
                }
                for account in refused.accounts {
                    let Some((&identity, _)) = self.accounts.iter().find(|(_, held)| held.account == account) else { continue };
                    error!("store: account {account} was claimed by another server; what its character did here since is lost");
                    self.forget(identity, known);
                    self.claimed.push(identity);
                }
                // Nothing of the batch was written: the rest goes again
                self.rewrite(carried);
            }
            Err(e) => {
                warn!("store: writing {} tiles and {} characters failed, writing them again: {e}", carried.tiles.len(), carried.characters.len());
                self.rewrite(carried);
            }
        }
    }

    /// Lets `identity`'s account go, and its character with it.
    fn forget(&mut self, identity: Identity, known: &mut Characters) {
        self.accounts.remove(&identity);
        self.written.remove(&identity);
        self.dormant.remove(&identity);
        self.leaving.remove(&identity);
        known.forget(identity);
    }

    /// Forgets each character that left and is kept as it left: its player
    /// may play it from another server next, so it is asked after again,
    /// and its account claimed, before it enters here.
    fn let_go(&mut self, playing: &Query<Playing>, known: &mut Characters) {
        if self.leaving.is_empty() {
            return;
        }
        for (character, ..) in playing {
            self.leaving.remove(&character.0);
        }
        let writing = |identity: &Identity| self.changed.contains(identity) || self.write.iter().any(|(carried, _)| carried.characters.iter().any(|(writing, _)| writing == identity) || carried.adjusted.iter().any(|(_, writing)| writing == identity));
        let kept: Vec<Identity> = self.leaving.iter().filter(|identity| !writing(identity)).copied().collect();
        for identity in kept {
            self.forget(identity, known);
        }
    }

    fn rewrite(&mut self, carried: Carried) {
        self.dirty.extend(carried.tiles);
        self.changed_dens.extend(carried.dens);
        self.changed_nests.extend(carried.nests);
        self.changed_bridges.extend(carried.bridges);
        self.changed_camps.extend(carried.camps);
        self.changed_hubs |= carried.hubs;
        self.changed_calendar |= carried.calendar;
        self.charted.extend(carried.leaves);
        self.spent.splice(0..0, carried.spent);
        self.changed_depots.extend(carried.depots);
        self.changed.extend(carried.characters.into_iter().map(|(identity, _)| identity));
        self.adjusted.extend(carried.adjusted);
        self.changed_playing |= carried.playing;
        self.homes.splice(0..0, carried.homes);
        // What it carried happened before anything noted since
        self.moved.splice(0..0, carried.moved);
        self.due |= carried.economy;
    }
}

/// The changed world as the game holds it, read for a write.
#[derive(bevy::ecs::system::SystemParam)]
struct World<'w> {
    changes: Res<'w, WorldChanges>,
    piles: Res<'w, Piles>,
    dens: Res<'w, Dens>,
    camps: Res<'w, Camps>,
    constructs: Res<'w, Constructs>,
    hubs: Res<'w, Hubs>,
    charts: Res<'w, Charts>,
    depots: Res<'w, Depots>,
}

/// From the first frame, a chunk's changes are on the map only once
/// recalled; the calendar stands where an admin left it; and the hubs and
/// the dens, which are known whole, are recalled before anything is
/// built, as are the maps, with a run of numbers for those made from here
/// on.
fn keep(
    mut changes: ResMut<WorldChanges>,
    mut hubs: ResMut<Hubs>,
    mut charts: ResMut<Charts>,
    mut depots: ResMut<Depots>,
    mut dens: ResMut<Dens>,
    mut runtime: ResMut<combat::RunTime>,
    islands: Res<Islands>,
    anchor: Res<crate::systems::world::Anchor>,
    settings: Res<Settings>,
    time: Res<Time>,
    mut keeper: ResMut<Keeper>,
) {
    changes.keep();
    if let Some((shift, held)) = block_on(keeper.store.calendar()).unwrap_or_else(|e| panic!("the store's calendar cannot be read: {e}")) {
        runtime.calendar.wall_at_zero = (anchor.0 as i128 + shift as i128).max(EARLIEST as i128) as u128;
        runtime.calendar.held = held.map(|held| (held as i128).max(EARLIEST as i128) as u128);
        keeper.calendar = (shift, held);
        info!("store: the calendar stands {shift} ms from the wall clock{}", if held.is_some() { ", held" } else { "" });
    }
    keeper.when = runtime.when(&time);
    let settled = block_on(keeper.store.settled((keeper.when - common_bevy::hubs::LATE).0 as i64)).unwrap_or_else(|e| panic!("the store's hubs cannot be read: {e}"));
    let residents = settled
        .residents
        .into_iter()
        .filter_map(|(provider, name, home, seen)| {
            let home: Option<Qrz> = serde_json::from_value(home).ok()?;
            Some((Identity::named(&provider, &name)?, home.map(|home| (home.q, home.r)), When(seen as u64)))
        })
        .collect::<Vec<_>>();
    info!("store: recalled {} hubs and {} players of late", settled.hubs.len(), residents.len());
    hubs.recall(settled.hubs, residents);
    hubs.take_changed();
    // Before anything asks what level a tile is, or whether it is quiet
    hubs.heed(*settings);
    hubs.age(keeper.when, crate::systems::dens::giving_way(&settings));
    let kept = block_on(keeper.store.charts()).unwrap_or_else(|e| panic!("the store's maps cannot be read: {e}"));
    let leaves = kept.len();
    for (map, chunk, tiles) in kept {
        match (u32::try_from(map), common_bevy::chart::Leaf::recalled(chunk, &tiles)) {
            // A leaf kept with nothing said of its hearths takes those the
            // hubs have now, the nearest there is to what stood, and is
            // kept again saying so
            (Ok(map), Some(leaf)) if common_bevy::chart::Leaf::unmarked(&tiles) => charts.recall_changed(map, leaf.marked(hubs.each().map(|(_, hearth, _)| hearth))),
            (Ok(map), Some(leaf)) => charts.recall(map, leaf),
            _ => error!("store: chunk {chunk:?} of map {map} cannot be read; the map lacks it"),
        }
    }
    info!("store: recalled {leaves} charted chunks");
    for (hub, held) in block_on(keeper.store.depots()).unwrap_or_else(|e| panic!("the store's depots cannot be read: {e}")) {
        let (stacks, unplayable) = stored::owneds(held);
        if !unplayable.is_empty() {
            error!("store: the depot at {hub:?} holds {} things this build cannot play; they stay kept", unplayable.len());
            keeper.deposited.insert(hub, unplayable);
        }
        depots.recall(hub, stacks);
    }
    let kept = block_on(keeper.store.dens()).unwrap_or_else(|e| panic!("the store's dens cannot be read: {e}"));
    info!("store: recalled {} dens", kept.len());
    for (site, state) in kept {
        for (island, tiles) in crate::systems::dens::sites_about(&islands, site) {
            dens.settle(island, &tiles);
        }
        let Some(den) = den::recalled(state) else { continue };
        if !dens.recall(site, den) {
            warn!("store: the den kept at {site:?} is on no site; it stays kept and does not stand");
        }
    }
    let nests = block_on(keeper.store.broken_nests()).unwrap_or_else(|e| panic!("the store's broken nests cannot be read: {e}"));
    info!("store: recalled {} broken nests", nests.len());
    for (site, since) in nests {
        dens.recall_broken(site, When(since as u64));
    }
    let bridges = block_on(keeper.store.bridges()).unwrap_or_else(|e| panic!("the store's bridges cannot be read: {e}"));
    info!("store: recalled {} bridges", bridges.len());
    for (of, [towers, spans]) in bridges {
        changes.recall_bridge(of, common_bevy::bridge::Built { towers: towers as u8, spans: spans as u32 });
    }
    // A wagon on the road is carried whether or not anyone is near its hearth
    for chunk in block_on(keeper.store.trips()).unwrap_or_else(|e| panic!("the store's wagons cannot be read: {e}")) {
        changes.holds(chunk);
    }
    number(&keeper.store, &mut charts);
}

/// Hands `charts` a run of numbers no map has.
fn number(store: &Store, charts: &mut Charts) {
    let (first, count) = block_on(store.numbers()).unwrap_or_else(|e| panic!("the store gives no numbers for maps: {e}"));
    let first = u32::try_from(first).expect("a map's number fits an item's");
    charts.numbered(first..first + count as u32);
}

/// Takes the settings as the store tells of a change to one: each hot
/// one is in force as it is now kept, one with no row as built, and
/// every client is told; a cold one waits for the next start. And takes
/// who the admins are, from the next thing one asks for, and what is asked
/// be changed of a player.
fn heed(
    heard: Res<Heard>,
    mut settings: ResMut<Settings>,
    mut admins: ResMut<Admins>,
    mut adjustments: ResMut<Adjustments>,
    mut waiting: Local<HashMap<Setting, i32>>,
    mut writer: MessageWriter<common_bevy::message::Do>,
) {
    let Ok(heard) = heard.0.lock() else { return };
    for Told { settings: rows, admins: marked, adjustments: asked } in heard.try_iter() {
        adjustments.told(asked.iter().filter_map(|row| {
            let asked = Identity::named(&row.provider, &row.name).zip(Adjustment::of(row.what, row.value)).map(|(who, what)| Asked { id: row.id, who, what });
            if asked.is_none() {
                warn!("store: this build cannot make the adjustment {row:?}; it stays asked for");
            }
            asked
        }));
        let marked: Admins = marked.iter().filter_map(|(provider, name)| Identity::named(provider, name)).collect();
        if *admins != marked {
            info!("store: {} players are admins", marked.count());
            *admins = marked;
        }
        let mut changed = false;
        for setting in Setting::ALL {
            let value = setting.held(rows.iter().find(|row| row.0 == setting.id()).map_or(setting.default(), |row| row.1));
            if setting.hot() {
                if settings.get(setting) != value {
                    settings.set(setting, value);
                    info!("store: {} is {value}", setting.name());
                    changed = true;
                }
            } else if waiting.insert(setting, value) != Some(value) && value != settings.get(setting) {
                info!("store: {} is {} and will be {value} once the server starts again", setting.name(), settings.get(setting));
            }
        }
        if changed {
            writer.write(common_bevy::message::Do { event: common_bevy::message::Event::Settings { settings: *settings } });
        }
    }
}

/// Takes an admin's rollback: lets the write in flight and every player
/// entering land, has the store put the world back as it was, and stops
/// the server with nothing more written. One to before the calendar's
/// earliest moment is refused.
fn roll_back(mut reader: MessageReader<common_bevy::message::Try>, mut known: ResMut<Characters>, mut keeper: ResMut<Keeper>, mut exit: MessageWriter<AppExit>) {
    for message in reader.read() {
        let common_bevy::message::Try { event: common_bevy::message::Event::Rollback { game, ms } } = message else { continue };
        if keeper.rolled {
            continue;
        }
        let when = keeper.when.0 as i64;
        let Some(ms) = i64::try_from(*ms).ok().filter(|&ms| ms <= when.saturating_sub(EARLIEST as i64)) else {
            warn!("store: a rollback of {ms} ms goes past what the calendar reads, and is refused");
            continue;
        };
        if let Some((carried, task)) = keeper.write.take() {
            let result = block_on(task);
            keeper.wrote(carried, result, &mut known);
        }
        for (identity, task) in std::mem::take(&mut keeper.entering) {
            // What it found may be undone: asked again, should this fail
            let _ = block_on(task);
            keeper.failed.1.push(identity);
        }
        match block_on(keeper.store.roll_back(*game, ms, when, keeper.calendar)) {
            Ok(undone) => {
                warn!("store: the world is rolled back {} ms of {} time, {undone} changes undone; the server stops, start it again", ms, if *game { "game" } else { "real" });
                keeper.rolled = true;
                exit.write(AppExit::Success);
            }
            Err(e) => error!("store: the rollback failed, and nothing is changed: {e}"),
        }
    }
}

/// Marks what the frame changed to be written, and when the next write is
/// due.
fn note(
    mut reader: MessageReader<TileChanged>,
    mut moved: MessageReader<Moved>,
    (bags, risen): (Query<&Character, Changed<Inventory>>, Query<&Character, Changed<Experience>>),
    (entered, mut gone, mut adjustments): (Query<(), Added<Character>>, RemovedComponents<Character>, ResMut<Adjustments>),
    (mut dens, mut changes): (ResMut<Dens>, ResMut<WorldChanges>),
    mut camps: ResMut<Camps>,
    mut hubs: ResMut<Hubs>,
    mut charts: ResMut<Charts>,
    mut depots: ResMut<Depots>,
    mut known: ResMut<Characters>,
    runtime: Res<combat::RunTime>,
    anchor: Res<crate::systems::world::Anchor>,
    time: Res<Time>,
    mut keeper: ResMut<Keeper>,
) {
    let keeper = &mut *keeper;
    keeper.when = runtime.when(&time);
    if charts.numbers_left() == 0 {
        number(&keeper.store, &mut charts);
    }
    let (charted, spent) = charts.take_changed();
    keeper.charted.retain(|(map, _)| !spent.contains(map));
    keeper.charted.extend(charted);
    keeper.spent.extend(spent);
    keeper.changed_depots.extend(depots.take_changed());
    let calendar = ((runtime.calendar.wall_at_zero as i128 - anchor.0 as i128) as i64, runtime.calendar.held.map(|held| held as i64));
    if calendar != keeper.calendar {
        keeper.calendar = calendar;
        keeper.changed_calendar = true;
    }
    // The admin console shows both, so neither waits
    let made = adjustments.take_made();
    let turned = !entered.is_empty() || gone.read().count() > 0;
    keeper.due |= turned || !made.is_empty();
    keeper.changed_playing |= turned;
    keeper.changed.extend(made.iter().map(|(_, identity)| *identity));
    keeper.adjusted.extend(made);
    let before = keeper.dirty.len() + keeper.changed.len() + keeper.moved.len();
    keeper.dirty.extend(reader.read().map(|changed| changed.tile));
    keeper.changed.extend(bags.iter().map(|character| character.0));
    // The ledger takes no entry of none, and one it refuses fails every write that carries it
    keeper.moved.extend(moved.read().copied().filter(|moved| {
        if moved.count == 0 {
            error!("store: {moved:?} moves nothing, and is left out of the ledger");
        }
        moved.count > 0
    }));
    keeper.due |= keeper.dirty.len() + keeper.changed.len() + keeper.moved.len() > before;
    // A character that left or earned something and a den that changed are
    // written before long, though no item moved
    keeper.changed.extend(risen.iter().map(|character| character.0));
    let left = known.take_left();
    keeper.changed.extend(&left);
    keeper.leaving.extend(left);
    keeper.changed_dens.extend(dens.take_changed());
    keeper.changed_nests.extend(dens.take_changed_nests());
    keeper.changed_bridges.extend(changes.take_bridged());
    keeper.changed_camps.extend(camps.take_changed());
    keeper.changed_hubs |= hubs.take_changed();
    keeper.homes.extend(hubs.take_moved());
}

/// Sends what the game asked after to the store.
fn ask(mut changes: ResMut<WorldChanges>, mut known: ResMut<Characters>, mut keeper: ResMut<Keeper>) {
    let wanted = changes.take_wanted();
    if !wanted.is_empty() {
        keeper.recall(wanted);
    }
    for identity in known.take_wanted() {
        if !keeper.asked(identity) {
            keeper.enter(identity);
        }
    }
    for (identity, name) in known.take_names_wanted() {
        keeper.call(identity, name);
    }
}

/// Lays what the store answered: a recalled chunk's tiles and piles, then
/// the chunk as held; a player's character, its account then held.
#[allow(clippy::too_many_arguments)]
fn receive(
    mut commands: Commands,
    mut changes: ResMut<WorldChanges>,
    mut piles: ResMut<Piles>,
    mut camps: ResMut<Camps>,
    mut constructs: ResMut<Constructs>,
    mut known: ResMut<Characters>,
    registry: Res<Islands>,
    mut keeper: ResMut<Keeper>,
) {
    // A tile as the world made it, the open ground, one under it or a deck's, laid or not: its
    // cover and whether it is the open one, and none where the column has no tile at
    // that level.
    let generated = |tile: Qrz| {
        if registry.ground_at(tile.q, tile.r).z == tile.z {
            Some((registry.cover_at(tile.q, tile.r), true))
        } else {
            let under = registry.under_at(tile.q, tile.r).into_iter().find(|(floor, _)| floor.ground.z == tile.z).map(|(_, cover)| cover);
            under.or_else(|| registry.deck_at(tile.q, tile.r).filter(|deck| deck.ground.z == tile.z).map(|_| common::Cover::NONE)).map(|cover| (cover, false))
        }
    };
    for (chunks, mut task) in std::mem::take(&mut keeper.recalls) {
        match block_on(poll_once(&mut task)) {
            None => keeper.recalls.push((chunks, task)),
            Some(Ok(recalled)) => {
                debug!("store: recalled {} chunks, {} changed tiles, {} piles", chunks.len(), recalled.tiles.len(), recalled.piles.len());
                for (tile, _) in recalled.tiles.iter().filter(|(tile, _)| generated(*tile).is_none()) {
                    warn!("store: the cover kept at {tile:?} names no tile of the world; it stays kept and is not laid");
                }
                changes.recall(recalled.tiles, &generated);
                for (key, held) in recalled.piles {
                    if generated(key.0).is_none() {
                        warn!("store: the pile kept at {key:?} names no tile of the world; it stays kept and is not laid");
                        continue;
                    }
                    // One kept before a pile said so has lain since now
                    let since = held.iter().find_map(stored::since).unwrap_or(keeper.when);
                    let (lots, mut unplayable) = stored::lots(held);
                    let mut lots = lots.into_iter();
                    if let Some(lot) = lots.next() {
                        piles.recall(key, lot, since);
                    }
                    // A slot holds one stack or piece: any more kept under it stay kept
                    unplayable.extend(lots.map(stored::lot));
                    if !unplayable.is_empty() {
                        error!("store: the pile at {key:?} holds {} things this build cannot lay there; they stay kept", unplayable.len());
                        keeper.lying.insert(key, unplayable);
                    }
                }
                for (hearth, state) in recalled.camps {
                    match camp::recalled(state, |q, r| registry.ground_at(q, r).z) {
                        Some((camp, dormant)) => {
                            camps.recall(hearth, camp);
                            if dormant.count() > 0 {
                                error!("store: the camp at {hearth:?} holds {} things this build cannot play; they stay kept", dormant.count());
                                keeper.camped.insert(hearth, dormant);
                            }
                        }
                        None => error!("store: the camp at {hearth:?} cannot be read; its hearth has none"),
                    }
                }
                for (tile, row) in recalled.constructs {
                    match hub::rebuilt(row) {
                        Some(built) => constructs.recall(tile, built),
                        None => error!("store: the construct on {tile:?} is of a builder this build cannot name; it is no one's"),
                    }
                }
                for (chunk, epoch) in recalled.epochs {
                    keeper.epochs.insert(chunk, epoch);
                    changes.recalled(chunk);
                }
            }
            Some(Err(e)) => {
                warn!("store: recalling {} chunks failed, asking again: {e}", chunks.len());
                keeper.failed.0.extend(chunks);
            }
        }
    }
    for (identity, mut task) in std::mem::take(&mut keeper.entering) {
        match block_on(poll_once(&mut task)) {
            None => keeper.entering.push((identity, task)),
            Some(Ok(Entered { account, epoch, character, name, state })) => {
                let kept = if state.is_null() {
                    None
                } else {
                    match character::recalled(state) {
                        Ok((kept, dormant)) => {
                            if dormant != Dormant::default() {
                                error!("store: character {character} of account {account} holds things this build cannot play; they stay kept: {dormant:?}");
                            }
                            keeper.dormant.insert(identity, dormant);
                            Some(kept)
                        }
                        Err(e) => {
                            error!("store: character {character} of account {account} cannot be read, and stays out of the world as it is: {e}");
                            keeper.unreadable.insert(identity);
                            continue;
                        }
                    }
                };
                debug!("store: recalled account {account}, character {character}");
                keeper.accounts.insert(identity, Held { account, epoch, character });
                if let Some(kept) = &kept {
                    let state = character::kept(kept, &keeper.dormant[&identity]);
                    keeper.written.insert(identity, state);
                }
                let called = name.as_deref().map(CharacterName::new);
                if let Some(Err(e)) = called {
                    error!("store: character {character} is called what this build has for no name, {name:?}: {e}");
                }
                known.recall(identity, called.and_then(Result::ok), kept);
            }
            Some(Err(e)) => {
                warn!("store: recalling a player failed, asking again: {e}");
                keeper.failed.1.push(identity);
            }
        }
    }
    for (identity, name, mut task) in std::mem::take(&mut keeper.naming) {
        match block_on(poll_once(&mut task)) {
            None => keeper.naming.push((identity, name, task)),
            Some(Ok(granted)) => known.called(identity, name, granted),
            Some(Err(e)) => {
                warn!("store: naming a character failed, asking again: {e}");
                keeper.unnamed.push((identity, name));
            }
        }
    }
    if let Some((carried, mut task)) = keeper.write.take() {
        match block_on(poll_once(&mut task)) {
            None => keeper.write = Some((carried, task)),
            Some(result) => keeper.wrote(carried, result, &mut known),
        }
    }
    for identity in std::mem::take(&mut keeper.claimed) {
        commands.trigger(crate::systems::renet::Presence::Elsewhere { identity });
    }
}

/// Writes what players changed: at once where an item moved, and every
/// `Setting::SaveInterval` otherwise, when it also asks again after what failed. A
/// write still in flight holds the next one back.
#[allow(clippy::too_many_arguments)]
fn flush(
    time: Res<Time<Real>>,
    settings: Res<Settings>,
    world: World,
    playing: Query<Playing>,
    mut known: ResMut<Characters>,
    mut keeper: ResMut<Keeper>,
) {
    keeper.let_go(&playing, &mut known);
    let now = Moment::ZERO + time.elapsed();
    let interval = now.since(keeper.flushed) >= settings.lasts(Setting::SaveInterval);
    if interval {
        keeper.flushed = now;
        let (chunks, players) = std::mem::take(&mut keeper.failed);
        if !chunks.is_empty() {
            keeper.recall(chunks);
        }
        for identity in players {
            keeper.enter(identity);
        }
        for (identity, name) in std::mem::take(&mut keeper.unnamed) {
            keeper.call(identity, name);
        }
    }
    if keeper.rolled || keeper.write.is_some() || !(interval || keeper.due) {
        return;
    }
    let (carried, batch) = keeper.batch(&world, &playing, &known, interval);
    if carried.is_empty() {
        return;
    }
    let store = keeper.store.clone();
    keeper.write = Some((carried, IoTaskPool::get().spawn(async move { store.write(batch).await })));
}

/// As the server stops, waits out the write in flight and writes the rest,
/// every character in the world with it.
fn flush_at_exit(
    mut exit: MessageReader<AppExit>,
    world: World,
    playing: Query<Playing>,
    mut known: ResMut<Characters>,
    mut keeper: ResMut<Keeper>,
) {
    if exit.read().count() == 0 || keeper.rolled {
        return;
    }
    let began = std::time::Instant::now();
    if let Some((carried, task)) = keeper.write.take() {
        let result = block_on(task);
        keeper.wrote(carried, result, &mut known);
    }
    let waited = began.elapsed();
    keeper.due = true;
    let (carried, batch) = keeper.batch(&world, &playing, &known, true);
    let gathered = began.elapsed() - waited;
    if carried.is_empty() {
        info!("store: nothing left to write as the server stopped: {waited:.1?} on the write in flight, {gathered:.1?} gathering");
        return;
    }
    let result = block_on(keeper.store.write(batch));
    let wrote = began.elapsed() - waited - gathered;
    match result {
        Ok(refused) if refused.is_empty() => info!(
            "store: wrote {} changed tiles and {} characters as the server stopped: {waited:.1?} on the write in flight, {gathered:.1?} gathering, {wrote:.1?} writing",
            carried.tiles.len(),
            carried.characters.len(),
        ),
        Ok(refused) => error!("store: the last write was refused, and what it carried is lost: {refused:?}"),
        Err(e) => error!("store: the last write failed, and what it carried is lost: {e}"),
    }
}
