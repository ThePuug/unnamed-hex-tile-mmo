use std::collections::{HashMap, HashSet};

use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task, block_on, futures_lite::future};
use common_bevy::{
    components::{heading::Heading, Loc},
    geometry::flat_top_tile_center,
    message::{Event, SummaryData, SummaryKey, *},
    summary::{ladder, mesh_region_lattice, part_tiles, sampled_by, summarize, summary_lattice, SummaryCell, SummarySource, LOD_LEVELS},
    summary_mesh::{MeshRegionKey, streamed_regions},
};

use crate::resources::event_registry::EventRegistry;
use crate::resources::summary_cache::SummaryCache;
use crate::systems::gathering::WorldChanges;

/// Per-client tracking of the summary regions sent and wanted.
#[derive(bevy::prelude::Component, Default)]
pub struct VisibleSummaryCache {
    /// Regions sent to this client, whole: a region is the unit, its
    /// summaries never sent apart.
    sent_regions: HashSet<MeshRegionKey>,
    /// Regions this client wants that are not computed yet, those its
    /// screen can show first, each nearest first; the feeder takes from the
    /// front as task slots free up.
    pending: Vec<MeshRegionKey>,
    /// The chunk and bearing the last pass was made for. A pass is made
    /// again only when either changes.
    passed_for: Option<(common_bevy::chunk::ChunkId, Heading)>,
    /// Heading steps clockwise of the heading the client's camera looks
    /// (`Event::Look`): the far view streams first where the heading so
    /// turned looks.
    look: u8,
    /// When this client first wanted each region it has not been sent.
    asked: HashMap<MeshRegionKey, std::time::Instant>,
}

impl VisibleSummaryCache {
    /// The bearing the far view streams first along for an actor heading
    /// `heading`: where its client's camera looks.
    fn facing(&self, heading: Heading) -> Heading {
        heading.turned(self.look as i32)
    }
}

/// Takes the bearing each client's camera looks along from its heading.
pub fn try_look(
    mut reader: MessageReader<Try>,
    mut query: Query<&mut VisibleSummaryCache>,
) {
    for message in reader.read() {
        let Try { event: Event::Look { ent, steps } } = message else { continue };
        if let Ok(mut vis_cache) = query.get_mut(*ent) {
            vis_cache.look = *steps;
        }
    }
}

/// In-flight async summary computation tasks (one per mesh region), and
/// the clients each one is computed for.
#[derive(Resource, Default)]
pub struct SummaryTaskQueue {
    /// Each task answers with how long it took, so the console reads the
    /// cost of a region the same way it reads a chunk's.
    tasks: Vec<(MeshRegionKey, Task<(Vec<SummaryData>, f32)>)>,
    /// Clients waiting on each region in flight: whoever asked first and
    /// whoever asked since, so a region is computed once and sent to all.
    waiting: HashMap<MeshRegionKey, Vec<Entity>>,
}

/// Maximum in-flight async region tasks across all players.
pub const MAX_SUMMARY_TASKS: usize = 16;

/// Region rings past a band's reach a sent region is kept before it is
/// taken back: a player on the edge is not sent the same region again
/// with every step.
const KEEP_RINGS: u32 = 1;

/// Whether any of a region can lie in the sector a player at `(px, pz)`
/// looks along `dir`, its centre judged with the slack of its own
/// circumradius: what of the far view the player's screen can show.
fn in_sector(key: &MeshRegionKey, px: f32, pz: f32, dir: Vec2) -> bool {
    let (wx, wz) = region_center(key);
    let to = Vec2::new(wx - px, wz - pz);
    let dist = to.length();
    let circum = common_bevy::summary::mesh_region_extent_wu(key.r) / 3.0_f32.sqrt();
    if dist <= circum {
        return true;
    }
    let slack = (circum / dist).min(1.0).asin();
    to.normalize().dot(dir) >= (common::camera::STREAM_SECTOR_HALF_ANGLE + slack).cos()
}

/// Rebuild what each player wants when their chunk or the bearing its
/// camera looks along changes: every region of every band, all round, that
/// is not sent, sent at once from the cache where every summary is
/// computed, queued as pending otherwise, those in the sector the camera
/// looks along first, each nearest first. Standing still costs nothing.
pub fn pass_summary_regions(
    mut writer: MessageWriter<Do>,
    mut query: Query<(Entity, &Loc, &Heading, &mut VisibleSummaryCache)>,
    summary_cache: Res<SummaryCache>,
    task_queue: Res<SummaryTaskQueue>,
    metrics: Res<crate::plugins::metrics::Metrics>,
) {
    let _t = metrics.time(&common::metrics::server::SUMMARY_PASS);
    let region_lat = mesh_region_lattice();
    for (ent, loc, heading, mut vis_cache) in query.iter_mut() {
        let bearing = vis_cache.facing(*heading);
        let here = (common_bevy::chunk::loc_to_chunk(**loc), bearing);
        if vis_cache.passed_for == Some(here) {
            continue;
        }
        vis_cache.passed_for = Some(here);

        let (cam_wx, cam_wz) = flat_top_tile_center(loc.q, loc.r, 1.0);
        let facing = bearing.to_world_dir();
        let visible_regions = streamed_regions(cam_wx, cam_wz, 0);

        // A region sent is taken back once it lies a ring past every band's
        // reach, whatever the heading (INV-005): the client holds exactly
        // what was sent and not taken back, and comes back to a region as
        // to one never seen.
        let kept = streamed_regions(cam_wx, cam_wz, KEEP_RINGS);
        let removals: Vec<MeshRegionKey> = vis_cache.sent_regions.iter().filter(|rk| !kept.contains(rk)).copied().collect();
        if !removals.is_empty() {
            metrics.record(&common::metrics::server::REGIONS_TAKEN_BACK, removals.len() as f64);
            vis_cache.sent_regions.retain(|rk| kept.contains(rk));
            writer.write(Do { event: Event::SummaryBatch { ent, additions: Vec::new(), removals } });
        }

        let mut cached_additions = Vec::new();
        let mut pending = Vec::new();
        for rk in &visible_regions {
            if vis_cache.sent_regions.contains(rk) {
                continue;
            }
            let cached: Option<Vec<SummaryData>> = region_lat.tiles_in_cell((rk.mn, rk.mm))
                .map(|(sq, sr)| {
                    summary_cache.get(&SummaryKey { r: rk.r, sq, sr })
                        .map(|cell| SummaryData { r: rk.r, sq, sr, cell })
                })
                .collect();
            match cached {
                Some(data) => {
                    cached_additions.extend(data);
                    vis_cache.sent_regions.insert(*rk);
                }
                None => pending.push(*rk),
            }
        }
        // What the screen can show first, then the rest of the far view
        // round the player, each nearest first.
        pending.sort_by(|a, b| {
            let behind = |rk: &MeshRegionKey| !in_sector(rk, cam_wx, cam_wz, facing);
            behind(a).cmp(&behind(b)).then_with(|| {
                region_distance_sq(a, cam_wx, cam_wz)
                    .partial_cmp(&region_distance_sq(b, cam_wx, cam_wz))
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
        });
        // A region is waited on from when it is first wanted until it is
        // sent or wanted no longer.
        let wanted: HashSet<MeshRegionKey> = pending.iter().copied().collect();
        let in_flight = |rk: &MeshRegionKey| task_queue.waiting.get(rk).is_some_and(|waiting| waiting.contains(&ent));
        vis_cache.asked.retain(|rk, _| wanted.contains(rk) || in_flight(rk));
        let now = std::time::Instant::now();
        for rk in &pending {
            vis_cache.asked.entry(*rk).or_insert(now);
        }
        vis_cache.pending = pending;

        if !cached_additions.is_empty() {
            writer.write(Do {
                event: Event::SummaryBatch { ent, additions: cached_additions, removals: Vec::new() },
            });
        }
    }
}

/// Feed the task budget from the front of every player's pending list, a
/// region at a time round the players so no one starves. A region already
/// in flight for another player gains a waiter instead of a task.
pub fn dispatch_summary_tasks(
    mut query: Query<(Entity, &mut VisibleSummaryCache)>,
    registry: Res<EventRegistry>,
    mut changes: ResMut<WorldChanges>,
    mut task_queue: ResMut<SummaryTaskQueue>,
    metrics: Res<crate::plugins::metrics::Metrics>,
) {
    let _t = metrics.time(&common::metrics::server::SUMMARY_DISPATCH);
    let mut budget = MAX_SUMMARY_TASKS.saturating_sub(task_queue.tasks.len());
    let mut players: Vec<(Entity, Mut<VisibleSummaryCache>)> = query.iter_mut().collect();
    let mut any = true;
    while budget > 0 && any {
        any = false;
        for (ent, vis_cache) in players.iter_mut() {
            if budget == 0 { break; }
            if vis_cache.pending.is_empty() { continue; }
            let rk = vis_cache.pending.remove(0);
            any = true;
            if let Some(waiters) = task_queue.waiting.get_mut(&rk) {
                waiters.push(*ent);
                continue;
            }
            budget -= 1;
            task_queue.waiting.insert(rk, vec![*ent]);
            // Changes kept under the region arrive after the task sets out
            // and move its summaries as any change does.
            let laid = takes_changes(rk.r).then(|| {
                let (min, max) = reach(&rk);
                changes.seek(min, max);
                changes.over(registry.clone())
            });
            let generated = registry.clone();
            let task = AsyncComputeTaskPool::get().spawn(async move {
                let start = std::time::Instant::now();
                let rl = mesh_region_lattice();
                let cells: Vec<(i64, i64)> = rl.tiles_in_cell((rk.mn, rk.mm)).map(|(sq, sr)| (sq as i64, sr as i64)).collect();
                generated.warm_level(common::summary::scale(rk.r) as i64, &cells);
                // Every summary's parts too, on the ground of the level a
                // third as wide, in one request: asked for a part at a
                // time, the ground is built a block or two at a time, on as
                // many threads.
                let part = common::summary::part_width(rk.r);
                let parts: Vec<(i64, i64)> = cells
                    .iter()
                    .flat_map(|&(sq, sr)| {
                        let (cq, cr) = common::summary::center_tile(rk.r, sq as i32, sr as i32);
                        common::summary::part_offsets(rk.r).map(|(dq, dr)| ((cq + dq) as i64 / part, (cr + dr) as i64 / part))
                    })
                    .collect();
                generated.warm_level(part, &parts);
                let data: Vec<SummaryData> = rl.tiles_in_cell((rk.mn, rk.mm))
                    .map(|(sq, sr)| {
                        let cell = match &laid {
                            Some(laid) => generate(rk.r, sq, sr, &generated, laid),
                            None => generate(rk.r, sq, sr, &generated, &generated),
                        };
                        SummaryData { r: rk.r, sq, sr, cell }
                    })
                    .collect();
                (data, start.elapsed().as_secs_f64() as f32 * 1000.0)
            });
            task_queue.tasks.push((rk, task));
        }
    }

    let backlog: usize = players.iter().map(|(_, c)| c.pending.len()).sum();
    metrics.record(&common::metrics::server::SUMMARY_IN_FLIGHT, task_queue.tasks.len() as f32);
    metrics.record(&common::metrics::server::SUMMARY_PENDING, backlog as f32);
    let oldest = players.iter().flat_map(|(_, c)| c.asked.values()).map(|asked| asked.elapsed().as_secs_f32() * 1000.0).fold(0.0, f32::max);
    metrics.record(&common::metrics::server::SUMMARY_OLDEST_WAIT, oldest);
}

/// Poll completed async summary tasks: into the cache, then to every
/// client waiting on the region.
pub fn poll_summary_tasks(
    mut writer: MessageWriter<Do>,
    mut summary_cache: ResMut<SummaryCache>,
    mut task_queue: ResMut<SummaryTaskQueue>,
    mut query: Query<&mut VisibleSummaryCache>,
    metrics: Res<crate::plugins::metrics::Metrics>,
) {
    let _t = metrics.time(&common::metrics::server::SUMMARY_POLL);
    let current = std::mem::take(&mut task_queue.tasks);
    let mut pending = Vec::new();

    for (region_key, mut task) in current {
        let Some((results, duration_ms)) = block_on(future::poll_once(&mut task)) else {
            pending.push((region_key, task));
            continue;
        };
        metrics.record(&common::metrics::server::SUMMARY_DURATION, duration_ms);
        let results: Vec<SummaryData> = results
            .into_iter()
            .map(|data| {
                let cell = summary_cache.get_or_insert(SummaryKey { r: data.r, sq: data.sq, sr: data.sr }, data.cell);
                SummaryData { cell, ..data }
            })
            .collect();
        for ent in task_queue.waiting.remove(&region_key).unwrap_or_default() {
            let Ok(mut vis_cache) = query.get_mut(ent) else { continue };
            vis_cache.sent_regions.insert(region_key);
            vis_cache.asked.remove(&region_key);
            writer.write(Do {
                event: Event::SummaryBatch { ent, additions: results.clone(), removals: Vec::new() },
            });
        }
    }

    task_queue.tasks = pending;
}

/// Whether summaries of radius `level` show what players changed: every
/// level but the last, which is the world as generated. A part of the
/// last is thousands of tiles no player has stood near, too many to count
/// on a frame and more than a clearing moves, and its reach would recall
/// every change kept for plates around.
fn takes_changes(level: u32) -> bool {
    level != *LOD_LEVELS.last().expect("the ladder has a level")
}

/// The summary at `(sq, sr)` on the lattice of radius `r`: its canopy from
/// the world as `generated`, which a change then moves through the part's
/// stats and so never counts twice; the rest from the world as `laid`,
/// with the players' changes over its samples.
fn generate(r: u32, sq: i32, sr: i32, generated: &impl SummarySource, laid: &impl SummarySource) -> SummaryCell {
    let mut cell = summarize(r, sq, sr, laid).expect("the registry has every tile");
    cell.canopy = common::summary::canopy_parts(r, sq, sr, generated).expect("the registry has every tile");
    cell
}

/// Take every change players made into the summaries. The part holding the
/// changed tile moves at every level that [`takes_changes`] by what the change took or left, a
/// summary never computed being computed first and a part never changed
/// counted first from its tiles as generated, which are built around the
/// player; so no change is missed and none counted twice. Each summary
/// sampling the tile reads its outcrop again, as players left it. A
/// summary whose drawing moved goes to every client its region was sent to.
pub fn revise_summaries(
    mut writer: MessageWriter<Do>,
    mut changes: ResMut<WorldChanges>,
    registry: Res<EventRegistry>,
    mut summary_cache: ResMut<SummaryCache>,
    query: Query<(Entity, &VisibleSummaryCache)>,
) {
    let fresh = changes.take_fresh();
    if fresh.is_empty() {
        return;
    }
    let generated = registry.clone();
    let laid = changes.over(registry.clone());
    let mut moved: HashSet<SummaryKey> = HashSet::new();
    for change in &fresh {
        for (level, sq, sr, part) in ladder(change.tile.q, change.tile.r).into_iter().filter(|&(level, ..)| takes_changes(level)) {
            let key = SummaryKey { r: level, sq, sr };
            let (cell, stats) = summary_cache.touch(key, || generate(level, sq, sr, &generated, &laid));
            let count = || {
                part_tiles(level, sq, sr, part).into_iter().fold([0; 3], |sum, (q, r)| {
                    let tally = common::Canopy::tally(generated.sample(q, r).expect("the registry has every tile").cover);
                    std::array::from_fn(|kind| sum[kind] + tally[kind])
                })
            };
            let canopy = stats.change(level, part, change.before, change.after, count);
            if cell.canopy[part] != canopy {
                cell.canopy[part] = canopy;
                moved.insert(key);
            }
        }
        for &level in LOD_LEVELS[1..].iter().filter(|&&level| takes_changes(level)) {
            let Some((sq, sr)) = sampled_by(level, change.tile.q, change.tile.r) else { continue };
            let key = SummaryKey { r: level, sq, sr };
            let Some(cell) = summary_cache.get_mut(&key) else { continue };
            let outcrop = summarize(level, sq, sr, &laid).expect("the registry has every tile").outcrop;
            if cell.outcrop != outcrop {
                cell.outcrop = outcrop;
                moved.insert(key);
            }
        }
    }
    let region_lat = mesh_region_lattice();
    for key in moved {
        let (mn, mm) = region_lat.cell_id(key.sq, key.sr);
        let region = MeshRegionKey { r: key.r, mn, mm };
        let cell = summary_cache.get(&key).expect("a moved summary is cached");
        let data = SummaryData { r: key.r, sq: key.sq, sr: key.sr, cell };
        for (ent, vis_cache) in &query {
            if vis_cache.sent_regions.contains(&region) {
                writer.write(Do { event: Event::SummaryBatch { ent, additions: vec![data], removals: Vec::new() } });
            }
        }
    }
}

/// World-space centre of a mesh region.
fn region_center(key: &MeshRegionKey) -> (f32, f32) {
    let summary_lat = summary_lattice(key.r);
    let region_lat = mesh_region_lattice();
    let region_center = region_lat.cell_center((key.mn, key.mm));
    let (cq, cr) = summary_lat.cell_center(region_center);
    flat_top_tile_center(cq, cr, 1.0)
}

/// The box of tiles, as `(q, r)` corners, holding every tile a summary of
/// `key` reads. A tile's [`ladder`] climbs through finer centres, each at
/// most a scale of its level from the last, so the steps sum to under two
/// scales of the region's level past its outermost centre.
fn reach(key: &MeshRegionKey) -> ((i32, i32), (i32, i32)) {
    let lattice = summary_lattice(key.r);
    let pad = 2 * lattice.scale;
    mesh_region_lattice().tiles_in_cell((key.mn, key.mm)).map(|id| lattice.cell_center(id)).fold(
        ((i32::MAX, i32::MAX), (i32::MIN, i32::MIN)),
        |((q0, r0), (q1, r1)), (q, r)| ((q0.min(q - pad), r0.min(r - pad)), (q1.max(q + pad), r1.max(r + pad))),
    )
}

/// Squared world-space distance from a mesh region's center to a point.
fn region_distance_sq(key: &MeshRegionKey, px: f32, pz: f32) -> f32 {
    let (wx, wz) = region_center(key);
    let dx = wx - px;
    let dz = wz - pz;
    dx * dx + dz * dz
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The far view streams first along the bearing the client's camera
    /// looks along: the heading until a look turns it.
    #[test]
    fn the_far_view_streams_where_the_camera_looks() {
        let heading = Heading::from_slot(5);
        assert_eq!(VisibleSummaryCache::default().facing(heading), heading);
        let mut app = App::new();
        app.add_message::<Try>();
        app.add_systems(Update, try_look);
        let player = app.world_mut().spawn(VisibleSummaryCache::default()).id();
        app.world_mut().write_message(Try { event: Event::Look { ent: player, steps: 12 } });
        app.update();
        let vis_cache = app.world().get::<VisibleSummaryCache>(player).expect("cache");
        assert_eq!(vis_cache.facing(heading), heading.reversed());
    }

    /// Every tile whose summary at a region's level lies in the region
    /// lies inside the region's reach.
    #[test]
    fn a_regions_reach_holds_every_tile_its_summaries_read() {
        for r in [4, 13] {
            let level = LOD_LEVELS.iter().position(|&l| l == r).expect("a level") - 1;
            let key = MeshRegionKey { r, mn: 1, mm: -1 };
            let ((q0, r0), (q1, r1)) = reach(&key);
            let slack = summary_lattice(r).scale;
            let mut found = 0;
            for q in q0 - slack..=q1 + slack {
                for rr in r0 - slack..=r1 + slack {
                    let (_, sq, sr, _) = ladder(q, rr)[level];
                    if mesh_region_lattice().cell_id(sq, sr) == (key.mn, key.mm) {
                        found += 1;
                        assert!((q0..=q1).contains(&q) && (r0..=r1).contains(&rr), "level {r}: ({q}, {rr}) lies outside the reach");
                    }
                }
            }
            assert!(found > 0, "level {r}: the region holds tiles");
        }
    }
}
