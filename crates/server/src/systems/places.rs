//! The dens, hubs and bridges a client is told of from afar.
//!
//! A client draws the far ground from the clouds, which know nothing of
//! what lives on it. So each den and each hub the server knows of is told
//! to every player within the far ground's reach, whole, and again each
//! time it stands otherwise ([`Places`], [`tell`]). A den puts itself here
//! (`dens::show_dens`), and a bridge itself (`bridges::stand_bridges`); a hub is read off its own ground ([`stand_hubs`]).

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;
use bevy::tasks::{block_on, futures_lite::future::poll_once, AsyncComputeTaskPool, Task};
use common_bevy::{
    chunk::{loc_to_chunk, ChunkId},
    components::Loc,
    hubs::{HubId, Hubs},
    message::{Do, Event},
    place::Place,
    relief::reach_tiles,
};
use qrz::Qrz;

use crate::{
    resources::{islands::Islands, Lobby},
    systems::{
        gathering::WorldChanges,
        settlers::{camp_of, cleared, Camps},
    },
};

/// Every den, hub and bridge there is to tell of, by the tile it is about, each
/// with the count at which it last came to stand as it does.
#[derive(Resource, Default)]
pub struct Places {
    stand: HashMap<Qrz, (Place, u64)>,
    changes: u64,
}

impl Places {
    /// `place` stands about `at` from here on.
    pub fn put(&mut self, at: Qrz, place: Place) {
        if self.stand.get(&at).is_none_or(|(stood, _)| *stood != place) {
            self.changes += 1;
            self.stand.insert(at, (place, self.changes));
        }
    }

    /// What stands about `at`.
    pub fn on(&self, at: Qrz) -> Option<&Place> {
        self.stand.get(&at).map(|(place, _)| place)
    }

    /// Whether anything stands about `at`.
    pub fn holds(&self, at: Qrz) -> bool {
        self.stand.contains_key(&at)
    }

    /// Lets go of every place `stays` says no of.
    pub fn keep(&mut self, stays: impl Fn(&Qrz, &Place) -> bool) {
        self.stand.retain(|at, (place, _)| stays(at, place));
    }
}

/// Where a hub's ground has come to: its island being solved off the main
/// thread, where laying what is kept of its tiles would solve it, or
/// solved.
pub enum Ground {
    Solving(Task<()>),
    Solved,
}

/// Has every hub within reach of a player stand among the [`Places`] as
/// players have left its ground, with what its settlers are to take down of it,
/// which a plan gave up. What is kept of that ground is asked for
/// first, whoever is or is not near it: a server started since holds none.
#[allow(clippy::too_many_arguments)]
pub fn stand_hubs(
    hubs: Res<Hubs>,
    camps: Res<Camps>,
    islands: Res<Islands>,
    lobby: Res<Lobby>,
    players: Query<&Loc>,
    mut changes: ResMut<WorldChanges>,
    mut places: ResMut<Places>,
    mut grounds: Local<HashMap<HubId, Ground>>,
) {
    let hearths: HashMap<HubId, Qrz> = hubs.each().map(|(id, (q, r), _)| (id, Qrz { q, r, z: 0 })).collect();
    grounds.retain(|id, _| hearths.contains_key(id));
    let stand: HashSet<Qrz> = hearths.values().copied().collect();
    places.keep(|at, place| !matches!(place, Place::Hub { .. }) || stand.contains(at));
    let near = |hearth: Qrz| lobby.right_values().filter_map(|&player| players.get(player).ok()).any(|loc| hearth.flat_distance(loc) <= reach_tiles());
    for (&id, &hearth) in hearths.iter().filter(|(_, &hearth)| near(hearth)) {
        let ground = grounds.entry(id).or_insert_with(|| {
            let islands = islands.clone();
            Ground::Solving(AsyncComputeTaskPool::get().spawn(async move {
                islands.elevation_at(hearth.q, hearth.r);
            }))
        });
        if let Ground::Solving(task) = ground {
            if block_on(poll_once(task)).is_none() {
                continue;
            }
            *ground = Ground::Solved;
        }
        let Some(ground) = hubs.ground(id) else { continue };
        // What a plan gave up may lie past the ground the hub has kept
        let given: &[(i32, i32)] = camp_of(&hubs, &camps, id).and_then(|key| camps.on(key)).map_or(&[], |camp| &camp.clearing);
        let chunks: HashSet<ChunkId> = ground.tiles.iter().chain(given).map(|&(q, r)| loc_to_chunk(Qrz { q, r, z: 0 })).collect();
        // Every one is asked for at once, not each as the last has come
        if chunks.into_iter().filter(|&chunk| !changes.holds(chunk)).count() > 0 {
            continue;
        }
        // What lies about is seen by no one so far off
        let stands = ground.tiles.iter().filter_map(|&(q, r)| Some(((q - hearth.q) as i16, (r - hearth.r) as i16, changes.over(q, r)?.without_piles()))).collect();
        // A building on more tiles than one falls on the one that holds it
        let falls = given.iter().filter(|&&(q, r)| changes.over(q, r).is_some_and(|cover| cleared(cover).is_some() && !common::building::annex(cover)));
        let falls = falls.map(|&(q, r)| ((q - hearth.q) as i16, (r - hearth.r) as i16)).collect();
        places.put(hearth, Place::Hub { stands, falls });
    }
}

/// Tells each player of every place within the far ground's reach that it
/// has not been told of as it stands, and of each it was told of that is
/// gone or out of reach.
pub fn tell(places: Res<Places>, lobby: Res<Lobby>, players: Query<&Loc>, mut told: Local<HashMap<Entity, HashMap<Qrz, u64>>>, mut writer: MessageWriter<Do>) {
    told.retain(|player, _| lobby.get_by_right(player).is_some());
    for &player in lobby.right_values() {
        let Ok(loc) = players.get(player) else { continue };
        let known = told.entry(player).or_default();
        let within = |at: &Qrz| at.flat_distance(loc) <= reach_tiles();
        for (&at, (place, change)) in places.stand.iter().filter(|(at, _)| within(at)) {
            if known.insert(at, *change) != Some(*change) {
                writer.write(Do { event: Event::Place { ent: player, at, place: Some(place.clone()) } });
            }
        }
        known.retain(|at, _| {
            let still = places.holds(*at) && within(at);
            if !still {
                writer.write(Do { event: Event::Place { ent: player, at: *at, place: None } });
            }
            still
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use common::{Content, Cover};

    /// A place counts as changed when it stands otherwise and only then,
    /// and is let go by its kind alone.
    #[test]
    fn a_place_is_told_again_only_as_it_changes() {
        let at = Qrz { q: 4, r: -2, z: 0 };
        let hub = |cover| Place::Hub { stands: vec![(1, 0, cover)], falls: Vec::new() };
        let mut places = Places::default();
        places.put(at, hub(Cover::NONE));
        let first = places.stand[&at].1;
        places.put(at, hub(Cover::NONE));
        assert_eq!(places.stand[&at].1, first, "the same again is no change");
        places.put(at, hub(Cover::NONE.with(0, Content::Pine)));
        let second = places.stand[&at].1;
        assert!(second > first);
        places.put(at, Place::Hub { stands: vec![(1, 0, Cover::NONE.with(0, Content::Pine))], falls: vec![(1, 0)] });
        assert!(places.stand[&at].1 > second, "what is to fall is told of, too");
        places.keep(|_, place| !matches!(place, Place::Den(_)));
        assert!(places.holds(at));
        places.keep(|_, place| !matches!(place, Place::Hub { .. }));
        assert!(!places.holds(at));
    }
}
