use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, poll_once};
use qrz::Qrz;
use std::sync::Arc;

use common_bevy::{
    chunk::{self, *},
    components::{
        behaviour::PlayerControlled,
        entity_type::{ decorator::*, *},
        heading::Heading,
        position::Position,
        *
    },
    message::{Component, Event, *},
    resources::map::*,
};
use crate::resources::event_registry::EventRegistry;
use crate::plugins::metrics::Metrics;
use common::metrics::server as m;
use crate::systems::{dens::Dens, gathering::WorldChanges};
use common::den::Site;




/// Cached chunk set, recomputed on chunk boundary crossings.
/// Tracks which chunks have been sent to this player so we only send new ones.
#[derive(bevy::prelude::Component)]
pub struct VisibleChunkCache {
    /// All chunks currently sent to this player
    pub sent: std::collections::HashSet<ChunkId>,
    /// Chunk this was computed for (detect boundary crossings)
    pub chunk_id: ChunkId,
}

/// Maximum concurrent async chunk-generation tasks. A spawn queues 1,387
/// chunks at once; unbounded task spawning saturates the async compute pool
/// in raster order, generating the radius-21 frontier before the chunks the
/// player is standing on. Pending work drains nearest-first instead.
pub const MAX_CHUNK_TASKS: usize = 16;

/// In-flight async chunk generation tasks.
/// Task returns (chunk, the den sites on it, duration_ms) so we can report
/// async metrics.
#[derive(Resource, Default)]
pub struct ChunkTaskQueue {
    tasks: Vec<(ChunkId, Task<(TerrainChunk, Vec<(Qrz, Site)>, f32)>)>,
    /// Chunks currently being generated (avoid duplicate tasks).
    in_flight: std::collections::HashSet<ChunkId>,
    /// Cache-missed chunks awaiting a task slot, drained nearest-first.
    pending: Vec<ChunkId>,
    /// Every player waiting on a chunk queued or in flight. Each is sent it
    /// when it lands: a chunk is generated once, but a second player's
    /// request for it is never lost to the first's.
    waiters: std::collections::HashMap<ChunkId, Vec<Entity>>,
    /// When a player first asked for each chunk not yet released to it.
    asked: std::collections::HashMap<ChunkId, std::time::Instant>,
}

impl ChunkTaskQueue {
    /// Records `ent` as waiting on `chunk_id`. True when the chunk is newly
    /// queued; false when it was queued or in flight already, so the request
    /// joins the waiters instead of raising a second task.
    fn enqueue(&mut self, chunk_id: ChunkId, ent: Entity) -> bool {
        self.asked.entry(chunk_id).or_insert_with(std::time::Instant::now);
        match self.waiters.entry(chunk_id) {
            std::collections::hash_map::Entry::Occupied(mut waiting) => {
                if !waiting.get().contains(&ent) {
                    waiting.get_mut().push(ent);
                }
                false
            }
            std::collections::hash_map::Entry::Vacant(slot) => {
                slot.insert(vec![ent]);
                self.pending.push(chunk_id);
                true
            }
        }
    }

    /// Everyone waiting on `chunk_id` who `holds` it still, released to be
    /// sent it. One whose sent set lost the chunk while it was queued has
    /// left its range and been told to evict it: sent it now, it would keep
    /// a chunk the server never evicts again (INV-005).
    fn release(&mut self, chunk_id: ChunkId, holds: impl Fn(Entity) -> bool) -> Vec<Entity> {
        self.asked.remove(&chunk_id);
        self.waiters.remove(&chunk_id).unwrap_or_default().into_iter().filter(|&ent| holds(ent)).collect()
    }

    /// How long the chunk a player has waited on longest has been asked
    /// for, in milliseconds; nought with none waited on.
    pub fn oldest_wait_ms(&self) -> f32 {
        self.asked.values().map(|asked| asked.elapsed().as_secs_f32() * 1000.0).fold(0.0, f32::max)
    }

    /// Queues `chunk_id` for no one, ahead of need: it is generated after
    /// every chunk a player waits on, and kept for whoever asks for it.
    pub fn prefetch(&mut self, chunk_id: ChunkId) {
        if let std::collections::hash_map::Entry::Vacant(slot) = self.waiters.entry(chunk_id) {
            slot.insert(Vec::new());
            self.pending.push(chunk_id);
        }
    }

    /// Chunks waiting on a task slot. What the queue is behind by: the
    /// in-flight count only says the budget is spent.
    pub fn pending_len(&self) -> usize { self.pending.len() }

    /// Chunks being generated now, up to `MAX_CHUNK_TASKS`.
    pub fn in_flight_len(&self) -> usize { self.in_flight.len() }
}

/// Streams the chunks within `FIXED_STREAM_RADIUS` of `new_chunk` to
/// `ent`: those `cache` holds beyond it are evicted, in batches, then
/// those it lacks are discovered in `calculate_visible_chunks`' order; one
/// sent already is left as it is (INV-005). A fresh cache evicts nothing.
fn stream(ent: Entity, new_chunk: ChunkId, cache: &mut VisibleChunkCache, writer: &mut MessageWriter<Try>) {
    let new_chunks = calculate_visible_chunks(new_chunk, FIXED_STREAM_RADIUS);
    let new_set: std::collections::HashSet<ChunkId> = new_chunks.iter().copied().collect();

    let evicted: Vec<ChunkId> = cache.sent.iter()
        .filter(|id| !new_set.contains(id))
        .copied()
        .collect();
    cache.sent.retain(|id| new_set.contains(id));

    if !evicted.is_empty() {
        use tinyvec::ArrayVec;
        for batch in evicted.chunks(64) {
            let mut chunks = ArrayVec::new();
            for &cid in batch { chunks.push(cid); }
            writer.write(Try { event: Event::EvictChunks { ent, chunks } });
        }
    }

    for &chunk_id in &new_chunks {
        if !cache.sent.contains(&chunk_id) {
            writer.write(Try { event: Event::DiscoverChunk { ent, chunk_id } });
            cache.sent.insert(chunk_id);
        }
    }

    cache.chunk_id = new_chunk;
}

/// Streams the chunks round a player as it first spawns.
pub fn do_spawn_discover(
    mut commands: Commands,
    mut reader: MessageReader<Do>,
    mut writer: MessageWriter<Try>,
    mut player_states: Query<&mut PlayerDiscoveryState>,
    query: Query<&Loc>,
    metrics: Res<Metrics>,
) {
    let mut _t = None;
    for message in reader.read() {
        let Do { event: Event::Spawn { ent, .. } } = message else { continue };
        _t.get_or_insert_with(|| metrics.time(&m::SPAWN_DISC));
        let ent = *ent;

        // Only process entities with PlayerDiscoveryState (players)
        let Ok(mut player_state) = player_states.get_mut(ent) else { continue };

        // Only its first `Spawn` streams: one is written again whenever a
        // client asks after the actor (`world::try_spawn`)
        if player_state.last_chunk.is_some() {
            continue;
        }

        let Ok(loc) = query.get(ent) else { continue };

        let current_chunk = loc_to_chunk(**loc);
        let mut cache = VisibleChunkCache { sent: std::collections::HashSet::new(), chunk_id: current_chunk };
        stream(ent, current_chunk, &mut cache, &mut writer);

        player_state.last_chunk = Some(current_chunk);

        commands.entity(ent).insert((
            cache,
            crate::systems::summary::VisibleSummaryCache::default(),
        ));
    }
}

/// Streams the chunks round a player again as its `Loc` crosses into
/// another chunk.
pub fn do_incremental(
    mut reader: MessageReader<Do>,
    mut writer: MessageWriter<Try>,
    mut player_queries: Query<(&mut PlayerDiscoveryState, &mut VisibleChunkCache)>,
    metrics: Res<Metrics>,
) {
    let mut _t = None;
    for message in reader.read() {
        let Do { event: Event::Incremental { ent, component } } = message else { continue; };
        let ent = *ent;
        let component = *component;

        // Only process Loc changes for chunk-based discovery
        let Component::Loc(loc) = component else { continue };
        _t.get_or_insert_with(|| metrics.time(&m::INCREMENTAL));

        let Ok((mut player_state, mut cache)) = player_queries.get_mut(ent) else { continue };

        let new_chunk = loc_to_chunk(*loc);

        // Skip if still in same chunk (cache is still valid)
        if cache.chunk_id == new_chunk {
            continue;
        }

        stream(ent, new_chunk, &mut cache, &mut writer);
        player_state.last_chunk = Some(new_chunk);
    }
}

/// Generate a chunk of terrain tiles, and the den sites among them (pure
/// computation, no ECS access).
pub(crate) fn generate_chunk(chunk_id: ChunkId, registry: &EventRegistry) -> (TerrainChunk, Vec<(Qrz, Site)>) {
    let mut tiles: tinyvec::ArrayVec<[(Qrz, EntityType, Option<common::grid::Water>, i8); 272]> = tinyvec::ArrayVec::new();
    let mut dens = Vec::new();
    let mut under = Vec::new();
    let coords: Vec<(i32, i32)> = chunk::chunk_tiles(chunk_id).collect();
    registry.warm(&coords);

    for &(q, r) in &coords {
        let ground = registry.ground_at(q, r);
        let z = ground.z;
        let water = registry.water_through_at(q, r);
        let cover = registry.cover_at(q, r);
        let qrz = Qrz { q, r, z };
        let typ = EntityType::Decorator(Decorator { cover, is_solid: true });
        tiles.push((qrz, typ, water, ground.fine));
        // Ground under ground is bare: the world grows nothing there.
        let bare = EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: true });
        under.extend(registry.under_at(q, r).into_iter().map(|(floor, roof)| (tiles.len() as u16 - 1, Qrz { q, r, z: floor.z }, bare, floor.fine, roof)));
        if let Some(site) = registry.den_at(q, r) {
            dens.push((qrz, site));
        }
    }

    (TerrainChunk::new(tiles, under), dens)
}

/// A chunk's tiles as sent: those open to the sky, and those under them.
type Packed = (tinyvec::ArrayVec<[(common::grid::Ground, EntityType, Option<common::grid::Water>); 272]>, Vec<(u16, common::grid::Ground, EntityType, i32)>);

/// Merge a chunk's tiles into the server Map for physics, collision and AI,
/// leaving ground already there alone, and build the tiles as sent: each
/// as generated with what players changed laid over it.
fn merge_and_pack(chunk: &TerrainChunk, map: &Map, changes: &WorldChanges) -> Packed {
    for &(qrz, typ, water, fine) in &chunk.tiles {
        if map.get(qrz).is_none() {
            map.insert(qrz, changes.laid_over(qrz, typ));
            map.set_water(qrz.q, qrz.r, water);
            map.set_fine(qrz, fine);
        }
    }
    for &(_, qrz, typ, fine, roof) in &chunk.under {
        if map.get(qrz).is_none() {
            map.insert_under(qrz, changes.laid_over(qrz, typ), roof);
            map.set_fine(qrz, fine);
        }
    }
    let under = chunk.under.iter().map(|&(place, qrz, typ, fine, roof)| (place, common::grid::Ground { z: qrz.z, fine }, changes.laid_over(qrz, typ), roof)).collect();
    (chunk.tiles.iter().map(|&(qrz, typ, water, fine)| (common::grid::Ground { z: qrz.z, fine }, changes.laid_over(qrz, typ), water)).collect(), under)
}

/// Dispatch chunk generation: cache hits → immediate Do, cache misses →
/// pending queue, drained nearest-first under MAX_CHUNK_TASKS async tasks;
/// a chunk whose kept changes are not yet recalled waits in the queue.
/// EvictChunks passthrough is handled here too.
pub fn try_discover_chunk(
    mut reader: MessageReader<Try>,
    mut writer: MessageWriter<Do>,
    mut world_cache: ResMut<WorldDiscoveryCache>,
    registry: Res<EventRegistry>,
    map: ResMut<Map>,
    mut task_queue: ResMut<ChunkTaskQueue>,
    locs: Query<&Loc>,
    mut changes: ResMut<WorldChanges>,
    holders: Query<&VisibleChunkCache>,
    metrics: Res<Metrics>,
) {
    for message in reader.read() {
        // Passthrough: EvictChunks Try → Do (server-authoritative eviction)
        if let Try { event: Event::EvictChunks { ent, chunks } } = message {
            metrics.record(&m::CHUNKS_EVICTED, chunks.len() as f64);
            writer.write(Do { event: Event::EvictChunks { ent: *ent, chunks: chunks.clone() } });
            continue;
        }
        if let Try { event: Event::DiscoverChunk { ent, chunk_id } } = message {
            let ent = *ent;
            let chunk_id = *chunk_id;

            // Cache hit → immediate send
            if world_cache.chunks.contains_key(&chunk_id) {
                metrics.record(&m::CHUNK_CACHE_HITS, 1);
                send_cached_chunk(&[ent], chunk_id, &mut world_cache, &*map, &changes, &mut writer);
                continue;
            }

            // Queued or in flight already: joins its waiters, served on completion.
            task_queue.enqueue(chunk_id, ent);
        }
    }

    // Drain pending nearest-first under the task budget. Runs every frame so
    // the backlog keeps flowing as tasks complete.
    if !task_queue.pending.is_empty() && task_queue.in_flight.len() < MAX_CHUNK_TASKS {
        // Farthest-first sort, by each chunk's nearest waiter, so the nearest
        // pops from the back.
        let mut pending = std::mem::take(&mut task_queue.pending);
        pending.sort_by_key(|&chunk_id| {
            let dist = task_queue.waiters.get(&chunk_id).into_iter().flatten()
                .filter_map(|&ent| locs.get(ent).ok())
                .map(|loc| loc_to_chunk(**loc).center().flat_distance(&chunk_id.center()))
                .min()
                .unwrap_or(i32::MAX);
            std::cmp::Reverse(dist)
        });

        let mut unrecalled = Vec::new();
        while task_queue.in_flight.len() < MAX_CHUNK_TASKS {
            let Some(chunk_id) = pending.pop() else { break };

            // Generated for another request while queued: send now.
            if world_cache.chunks.contains_key(&chunk_id) {
                let waiting = task_queue.release(chunk_id, |ent| holders.get(ent).is_ok_and(|held| held.sent.contains(&chunk_id)));
                send_cached_chunk(&waiting, chunk_id, &mut world_cache, &*map, &changes, &mut writer);
                continue;
            }

            // Built before its kept changes are laid, a tile would go out
            // as generated where players changed it.
            if !changes.holds(chunk_id) {
                unrecalled.push(chunk_id);
                continue;
            }

            task_queue.in_flight.insert(chunk_id);
            metrics.record(&m::CHUNK_GENERATED, 1);
            let reg = registry.clone();
            let task = AsyncComputeTaskPool::get().spawn(async move {
                let start = std::time::Instant::now();
                let (chunk, dens) = generate_chunk(chunk_id, &reg);
                let duration_ms = start.elapsed().as_secs_f64() as f32 * 1000.0;
                (chunk, dens, duration_ms)
            });
            task_queue.tasks.push((chunk_id, task));
        }

        pending.extend(unrecalled);
        task_queue.pending = pending;
    }
}

/// Send a cached chunk to every client in `ents` and merge its tiles into
/// the server Map.
fn send_cached_chunk(
    ents: &[Entity],
    chunk_id: ChunkId,
    world_cache: &mut WorldDiscoveryCache,
    map: &Map,
    changes: &WorldChanges,
    writer: &mut MessageWriter<Do>,
) {
    world_cache.access_order.get_or_insert(chunk_id, || ());
    let chunk = Arc::clone(world_cache.chunks.get(&chunk_id).unwrap());
    let (tiles, under) = merge_and_pack(&chunk, map, changes);
    for &ent in ents {
        writer.write(Do {
            event: Event::ChunkData { ent, chunk_id, tiles: tiles.clone(), under: under.clone() }
        });
    }
}

/// Poll completed async chunk tasks. Inserts into Map + cache, sends ChunkData.
pub fn poll_chunk_tasks(
    mut writer: MessageWriter<Do>,
    mut world_cache: ResMut<WorldDiscoveryCache>,
    map: ResMut<Map>,
    mut task_queue: ResMut<ChunkTaskQueue>,
    metrics: Res<Metrics>,
    changes: Res<WorldChanges>,
    mut den_sites: ResMut<Dens>,
    holders: Query<&VisibleChunkCache>,
) {
    let mut _t = None;
    let mut pending = Vec::new();
    let current = std::mem::take(&mut task_queue.tasks);

    for (chunk_id, mut task) in current {
        if let Some((chunk, dens, duration_ms)) = block_on(poll_once(&mut task)) {
            _t.get_or_insert_with(|| metrics.time(&m::CHUNK_POLL));
            metrics.record(&m::CHUNK_DURATION, duration_ms);
            let chunk = Arc::new(chunk);

            // Insert into world cache
            if world_cache.chunks.len() >= world_cache.max_chunks {
                if let Some((evicted_id, _)) = world_cache.access_order.pop_lru() {
                    world_cache.chunks.remove(&evicted_id);
                }
            }
            world_cache.chunks.insert(chunk_id, Arc::clone(&chunk));
            world_cache.access_order.get_or_insert(chunk_id, || ());
            for (tile, site) in dens {
                den_sites.found(tile, site);
            }

            let (tiles, under) = merge_and_pack(&chunk, &map, &changes);
            for ent in task_queue.release(chunk_id, |ent| holders.get(ent).is_ok_and(|held| held.sent.contains(&chunk_id))) {
                writer.write(Do {
                    event: Event::ChunkData { ent, chunk_id, tiles: tiles.clone(), under: under.clone() }
                });
            }

            task_queue.in_flight.remove(&chunk_id);
        } else {
            pending.push((chunk_id, task));
        }
    }

    task_queue.tasks = pending;
}

/// Puts a player on the ground at the tile it asks for, as a spawn does:
/// standing on the terrain there, whatever the map holds yet, and the tile
/// broadcast so the stream, the area of interest and every client follow.
/// The ground there is read off the frame, so the player moves once it is:
/// ground no one has stood near can take the world's generator longer to
/// build than a connection waits on a frame. It is read on a thread of its
/// own, never queued behind the chunks and summaries the stream has asked
/// for. A player's later ask for another tile replaces one still waiting;
/// an ask for the same tile leaves it be. Any connection may move its own
/// entity; there is no admin identity on the wire.
pub fn try_teleport(
    mut reader: MessageReader<Try>,
    mut writer: MessageWriter<Do>,
    mut query: Query<(&mut Loc, &mut Position, &mut AirTime), With<PlayerControlled>>,
    registry: Res<EventRegistry>,
    mut waiting: Local<std::collections::HashMap<Entity, ((i32, i32), std::thread::JoinHandle<Qrz>)>>,
) {
    for message in reader.read() {
        let Try { event: Event::Teleport { ent, qrz } } = message else { continue };
        let (ent, q, r) = (*ent, qrz.q, qrz.r);
        if !query.contains(ent) || waiting.get(&ent).is_some_and(|(to, _)| *to == (q, r)) {
            continue;
        }
        let registry = registry.clone();
        waiting.insert(ent, ((q, r), std::thread::spawn(move || Qrz { q, r, z: registry.elevation_at(q, r) + 1 })));
    }
    let landed: Vec<Entity> = waiting.iter().filter(|(_, (_, read))| read.is_finished()).map(|(&ent, _)| ent).collect();
    for ent in landed {
        let (_, read) = waiting.remove(&ent).expect("a landed teleport is waiting");
        let qrz = read.join().expect("the teleport's ground read");
        let Ok((mut loc, mut position, mut airtime)) = query.get_mut(ent) else { continue };
        *loc = Loc::new(qrz);
        *position = Position::at_tile(qrz);
        airtime.state = None;
        info!("teleport: {ent} to {qrz:?}");
        writer.write(Do { event: Event::Incremental { ent, component: Component::Loc(*loc) } });
        writer.write(Do { event: Event::Teleport { ent, qrz } });
    }
}

/// Broadcast heading changes to clients

/// Detects when Heading components change and broadcasts them as Incremental events.
/// This ensures clients see NPCs facing the correct direction and can calculate proper
/// interpolation targets for remote players.
pub fn broadcast_heading_changes(
    mut writer: MessageWriter<Try>,
    query: Query<(Entity, &Heading), Changed<Heading>>,
) {
    for (ent, &heading) in &query {
        writer.write(Try {
            event: Event::Incremental {
                ent,
                component: Component::Heading(heading),
            },
        });
    }
}

#[cfg(test)]
mod chunk_queue_tests {
    use super::*;

    #[test]
    fn a_second_request_for_a_queued_chunk_joins_its_waiters() {
        let mut world = World::new();
        let (a, b) = (world.spawn_empty().id(), world.spawn_empty().id());
        let mut queue = ChunkTaskQueue::default();
        let chunk = ChunkId(3, -2);

        assert!(queue.enqueue(chunk, a));
        assert!(!queue.enqueue(chunk, b));
        assert!(!queue.enqueue(chunk, a));
        assert_eq!(queue.pending, vec![chunk]);

        assert_eq!(queue.release(chunk, |_| true), vec![a, b]);
        assert!(queue.release(chunk, |_| true).is_empty());
    }

    /// A player that left a chunk's range while it was queued is not sent
    /// it as it lands; the one still holding it is.
    #[test]
    fn a_chunk_lands_only_with_those_still_holding_it() {
        let mut world = World::new();
        let (left, stayed) = (world.spawn_empty().id(), world.spawn_empty().id());
        let mut queue = ChunkTaskQueue::default();
        let chunk = ChunkId(5, 1);

        queue.enqueue(chunk, left);
        queue.enqueue(chunk, stayed);
        assert_eq!(queue.release(chunk, |ent| ent == stayed), vec![stayed]);
        assert!(queue.release(chunk, |_| true).is_empty(), "the one who left is not held over for later");
    }
}
