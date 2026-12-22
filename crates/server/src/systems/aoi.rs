//! # Area of interest
//!
//! Which actors each client holds. A client sees the world as its lobby
//! entry, its character or an actor it views, and holds the actors that
//! stand near that one: [`update_area_of_interest`] sends each as it comes
//! near enough and takes it off as it goes, and everything about an actor
//! goes to the clients [`Loaded`] says hold it.
//!
//! A foe lurking beyond its reach of a player (`targeting::unseen`) is held
//! by no client of that player's: nothing about it is sent there, so no
//! client, however altered, learns where it lurks.

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;
use common::network::Channel;
use crate::network::ServerNet;

use common_bevy::{
    chunk::CHUNK_SPACING,
    components::{
        behaviour::Side,
        resources::RespawnTimer,
        status::Status,
        AttackRange, Loc,
    },
    message::{Do, Event},
    plugins::nntree::{NNTree, NearestNeighbor},
    systems::targeting::unseen,
};
use crate::{
    plugins::metrics::Metrics,
    resources::Lobby,
    systems::world::Synced,
};

/// AOI radius: entities within this many tiles are visible to players,
/// which is as far as the tiles are drawn
/// (`common_bevy::summary::TILES_REACH_WU`): an actor stands on tiles, and
/// past them the ground is a summary with nothing on it to stand an actor
/// by. Counted in tiles the way the neighbour index measures, by which a
/// tile is as little as a world unit and a half from the next.
pub(crate) const AOI_RADIUS: i32 = (common_bevy::summary::TILES_REACH_WU / 1.5) as i32 + 1;

/// How far an actor a client holds may stand and be held still. Past
/// `AOI_RADIUS`, so one pacing the edge does not come and go with each
/// step, and well within the chunks a client is streamed, so it never
/// stands on ground the client lacks.
pub(crate) const EXIT_RADIUS: i32 = AOI_RADIUS + CHUNK_SPACING;

/// Which actors each client holds, told from both sides: who sees an
/// actor, and what a seer's client holds. A seer is a lobby entry, and
/// never among those that see it: its own client has it from entering.
#[derive(Resource, Default)]
pub struct Loaded {
    seers: HashMap<Entity, HashSet<Entity>>,
    held: HashMap<Entity, HashSet<Entity>>,
    /// The actors lurking when who sees them was last chosen
    lurking: HashSet<Entity>,
}

impl Loaded {
    /// The lobby entries whose clients hold `actor`.
    pub fn seers(&self, actor: Entity) -> impl Iterator<Item = Entity> + '_ {
        self.seers.get(&actor).into_iter().flatten().copied()
    }

    /// The actors `seer`'s client holds.
    fn held(&self, seer: Entity) -> impl Iterator<Item = Entity> + '_ {
        self.held.get(&seer).into_iter().flatten().copied()
    }

    /// Whether `seer`'s client holds `actor`.
    pub fn holds(&self, seer: Entity, actor: Entity) -> bool {
        self.held.get(&seer).is_some_and(|held| held.contains(&actor))
    }

    fn load(&mut self, seer: Entity, actor: Entity) {
        self.seers.entry(actor).or_default().insert(seer);
        self.held.entry(seer).or_default().insert(actor);
    }

    fn unload(&mut self, seer: Entity, actor: Entity) {
        for (map, key, other) in [(&mut self.seers, actor, seer), (&mut self.held, seer, actor)] {
            if let Some(set) = map.get_mut(&key) {
                set.remove(&other);
                if set.is_empty() {
                    map.remove(&key);
                }
            }
        }
    }

    /// `actor` is on no client any more: the seers that held it.
    pub fn gone(&mut self, actor: Entity) -> Vec<Entity> {
        self.lurking.remove(&actor);
        let seers: Vec<Entity> = self.seers(actor).collect();
        for &seer in &seers {
            self.unload(seer, actor);
        }
        seers
    }

    /// `seer` sees no longer: its client left the world.
    pub fn left(&mut self, seer: Entity) {
        for actor in self.held.remove(&seer).unwrap_or_default() {
            self.unload(seer, actor);
        }
    }

    /// `seer`'s client sees the world as `next` from here on, and holds
    /// what it held.
    pub fn hand_over(&mut self, seer: Entity, next: Entity) {
        let held: Vec<Entity> = self.held(seer).collect();
        self.left(seer);
        for actor in held.into_iter().filter(|&actor| actor != next) {
            self.load(next, actor);
        }
    }

    /// Notes whether `actor` lurks; true where that changed.
    fn lurks(&mut self, actor: Entity, lurking: bool) -> bool {
        if lurking { self.lurking.insert(actor) } else { self.lurking.remove(&actor) }
    }
}

/// What a player's sight of an actor turns on beside distance: who is
/// hostile to whom, and whether it lurks beyond its reach.
type Sight = (&'static Loc, Option<&'static Status>, Option<&'static AttackRange>, Option<&'static Side>);

/// Whether `seer`'s client is kept from `seen`: a foe of its lurking beyond
/// its own reach of it, as no foe on the server sees it (`targeting::unseen`).
fn withheld(sights: &Query<Sight>, seen: Entity, seer: Entity) -> bool {
    let (Ok((at, status, reach, side)), Ok((from, _, _, own))) = (sights.get(seen), sights.get(seer)) else { return false };
    own.zip(side).is_some_and(|(own, theirs)| own.is_hostile_to(*theirs))
        && unseen(status, reach.copied().unwrap_or_default().0, at.flat_distance(from))
}

/// Whether `seer`'s client is to hold `seen`, which it `held` or not: near
/// enough to come, or not yet far enough to go, and not kept from it.
fn shown(sights: &Query<Sight>, seen: Entity, seer: Entity, held: bool) -> bool {
    let (Ok((&at, ..)), Ok((&from, ..))) = (sights.get(seen), sights.get(seer)) else { return false };
    let reach = if held { EXIT_RADIUS } else { AOI_RADIUS } as i64;
    NearestNeighbor::new(seen, at).within_tiles(&from, reach) && !withheld(sights, seen, seer)
}

/// Puts each actor on the clients that are to hold it and takes it off
/// those that are not, as actors move, begin or end a lurk, stand again
/// after dying, or go.
///
/// What an actor that moved may change is itself on the clients near it
/// and on those that hold it already, however far they now are; and where
/// a client sees as it, what is near it and what that client holds.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn update_area_of_interest(
    changed: Query<
        (Entity, Ref<Loc>, Option<&Status>),
        (Or<(Changed<Loc>, Changed<Status>)>, Without<RespawnTimer>, With<NearestNeighbor>),
    >,
    mut gone: RemovedComponents<NearestNeighbor>,
    actors: Query<Synced, Without<RespawnTimer>>,
    sights: Query<Sight>,
    nntree: Res<NNTree>,
    lobby: Res<Lobby>,
    mut loaded: ResMut<Loaded>,
    mut conn: ResMut<ServerNet>,
    metrics: Res<Metrics>,
    mut near: Local<Vec<Entity>>,
    mut pairs: Local<Vec<(Entity, Entity)>>,
) {
    if changed.is_empty() && gone.is_empty() { return; }
    let _t = metrics.time(&common::metrics::server::AOI);
    // One that left the world with no word of it, a character whose player left
    for ent in gone.read() {
        let seeing = loaded.gone(ent).into_iter().filter_map(|seer| lobby.get_by_right(&seer)).copied();
        conn.send_each(seeing, Channel::Ordered, &Do { event: Event::Despawn { ent, died: false } });
    }
    for (ent, loc, status) in &changed {
        // A status changes each tick its effects count down; of those
        // changes only a lurk begun or ended changes who sees it
        let flipped = loaded.lurks(ent, status.is_some_and(Status::is_lurking));
        if !loc.is_changed() && !flipped {
            continue;
        }
        near.clear();
        near.extend(nntree.within_tiles(*loc, AOI_RADIUS as i64).map(|nn| nn.ent).filter(|&near| near != ent));

        // Each `(seer, seen)` this may change, one held and near once
        pairs.clear();
        pairs.extend(loaded.seers(ent).map(|seer| (seer, ent)));
        pairs.extend(near.iter().filter(|seer| lobby.contains_right(*seer)).map(|&seer| (seer, ent)));
        if lobby.contains_right(&ent) {
            pairs.extend(loaded.held(ent).map(|seen| (ent, seen)));
            pairs.extend(near.iter().map(|&seen| (ent, seen)));
        }
        pairs.sort_unstable();
        pairs.dedup();

        for &(seer, seen) in &*pairs {
            let Some(&client_id) = lobby.get_by_right(&seer) else { continue };
            let held = loaded.holds(seer, seen);
            let shown = shown(&sights, seen, seer, held);
            if shown && !held {
                // One waiting to respawn is on no client until it stands
                let Ok(synced) = actors.get(seen) else { continue };
                loaded.load(seer, seen);
                for event in synced.events(seen) {
                    conn.send(client_id, Channel::Ordered, &event);
                }
            } else if held && !shown {
                loaded.unload(seer, seen);
                conn.send(client_id, Channel::Ordered, &Do { event: Event::Despawn { ent: seen, died: false } });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use common_bevy::components::status::Timed;
    use qrz::Qrz;

    #[test]
    fn a_players_client_is_kept_from_a_foe_lurking_beyond_its_reach() {
        let mut world = World::new();
        let at = |q| Loc::new(Qrz { q, r: 0, z: 0 });
        let lurking = || Status { lurk: Some(Timed { pace: 1.0, remaining: 5.0 }), ..default() };
        let player = world.spawn((at(0), Side::PLAYERS)).id();
        let far = world.spawn((at(5), Side::WILD, lurking())).id();
        let near = world.spawn((at(2), Side::WILD, lurking())).id();
        let reaching = world.spawn((at(5), Side::WILD, lurking(), AttackRange(5))).id();
        let ally = world.spawn((at(5), Side::PLAYERS, lurking())).id();
        let standing = world.spawn((at(5), Side::WILD)).id();

        let kept = world.run_system_once(move |sights: Query<Sight>| {
            [far, near, reaching, ally, standing].map(|seen| withheld(&sights, seen, player))
        }).unwrap();

        assert_eq!(kept, [true, false, false, false, false], "only the foe lurking beyond its own reach is kept away");
    }

    #[test]
    fn an_actor_held_goes_further_off_than_one_comes() {
        let mut world = World::new();
        let at = |q| Loc::new(Qrz { q, r: 0, z: 0 });
        let seer = world.spawn(at(0)).id();
        let seen = [AOI_RADIUS, AOI_RADIUS + 1, EXIT_RADIUS, EXIT_RADIUS + 1].map(|q| world.spawn(at(q)).id());
        let nowhere = world.spawn_empty().id();

        let said = world.run_system_once(move |sights: Query<Sight>| {
            [false, true].map(|held| seen.map(|seen| shown(&sights, seen, seer, held)))
        }).unwrap();
        assert_eq!(said, [[true, false, false, false], [true, true, true, false]]);
        assert!(!world.run_system_once(move |sights: Query<Sight>| shown(&sights, nowhere, seer, true)).unwrap(), "one that is nowhere is on no client");
    }

    #[test]
    fn what_a_client_holds_reads_the_same_from_both_sides() {
        let [a, b, x, y] = [1, 2, 3, 4].map(|id| Entity::from_raw_u32(id).unwrap());
        let mut loaded = Loaded::default();
        for (seer, actor) in [(a, x), (a, y), (b, x)] {
            loaded.load(seer, actor);
        }
        assert!(loaded.holds(a, x) && loaded.holds(b, x) && !loaded.holds(b, y));

        // b's client now sees as y, which it is not told it holds
        loaded.load(b, y);
        loaded.hand_over(b, y);
        assert!(loaded.holds(y, x) && !loaded.holds(y, y) && !loaded.holds(b, x));

        assert_eq!(loaded.gone(x).into_iter().collect::<HashSet<_>>(), HashSet::from([a, y]), "both held it");
        assert!(loaded.seers(x).next().is_none() && loaded.held(a).eq([y]), "and neither does now");
        loaded.left(a);
        assert!(loaded.seers.is_empty() && loaded.held.is_empty(), "nothing is kept of what is no more");
    }
}
