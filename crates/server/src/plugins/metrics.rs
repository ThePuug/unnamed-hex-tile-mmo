//! The server's metrics (`common::metrics::server`), recorded by any
//! system through [`Metrics`] and published to `metrics::SERVER_GROUP`
//! every [`INTERVAL`].

use std::time::{Duration, Instant};

use bevy::prelude::*;

use common::metrics::{self, server as m, Recorder};
use common_bevy::resources::map::Map;
use crate::resources::Lobby;

/// How often the metrics are published.
const INTERVAL: Duration = Duration::from_secs(2);

/// The fixed tick's budget, in milliseconds.
const TICK_BUDGET_MS: f32 = 125.0;

/// The server's recorder: `metrics.record(&m::X, value)`,
/// `metrics.time(&m::X)`.
#[derive(Resource, Deref)]
pub struct Metrics(Recorder);

/// When the metrics were last published, on the real clock: the server's
/// own is held back in a slow frame, and what it counts would read as if it
/// never fell behind.
#[derive(Resource, Default)]
struct Published(Duration);

pub struct MetricsPlugin;

impl Plugin for MetricsPlugin {
    fn build(&self, app: &mut App) {
        let group = metrics::SERVER_GROUP;
        let publisher = metrics::publisher(group).unwrap_or_else(|e| panic!("no metrics publisher on {group}: {e}"));
        app.insert_resource(Metrics(Recorder::new(Some(publisher))))
            .init_resource::<Published>()
            .insert_resource(TickTimer::default())
            .add_systems(FixedFirst, tick_timer_start)
            .add_systems(FixedLast, tick_timer_end)
            .add_systems(Update, track_frame_time)
            .add_systems(Update, (gather, publish).chain().run_if(due));
    }
}

fn due(published: Res<Published>, time: Res<Time<Real>>) -> bool {
    time.elapsed().saturating_sub(published.0) >= INTERVAL
}

fn publish(metrics: Res<Metrics>, mut published: ResMut<Published>, time: Res<Time<Real>>) {
    metrics.publish(time.elapsed().as_secs_f64());
    published.0 = time.elapsed();
}

#[derive(Resource, Default)]
struct TickTimer(Option<Instant>);

fn tick_timer_start(mut timer: ResMut<TickTimer>) {
    timer.0 = Some(Instant::now());
}

fn tick_timer_end(timer: Res<TickTimer>, metrics: Res<Metrics>) {
    if let Some(start) = timer.0 {
        let ms = start.elapsed().as_secs_f64() as f32 * 1000.0;
        metrics.record(&m::TICK_DURATION, ms);
        metrics.record(&m::TICK_PEAK, ms);
        metrics.record(&m::TICK_COUNT, 1);
        if ms > TICK_BUDGET_MS {
            metrics.record(&m::TICK_OVERRUNS, 1);
        }
    }
}

/// Real time: the virtual clock's step is capped, and a longer frame would
/// read as the cap.
fn track_frame_time(time: Res<Time<Real>>, metrics: Res<Metrics>) {
    let ms = time.delta().as_secs_f64() as f32 * 1000.0;
    metrics.record(&m::FRAME_DURATION, ms);
    metrics.record(&m::FRAME_PEAK, ms);
    if ms > TICK_BUDGET_MS {
        metrics.record(&m::FRAME_OVERRUNS, 1);
        warn!("frame took {:.1}ms (budget {TICK_BUDGET_MS}ms)", ms);
    }
}

/// The gauges read only as a publication is due: the world, the process,
/// the network and what the world holds.
#[allow(clippy::too_many_arguments)]
fn gather(
    metrics: Res<Metrics>,
    map: Res<Map>,
    lobby: Res<Lobby>,
    conn: Res<crate::network::ServerNet>,
    npc_query: Query<(), (With<common_bevy::components::entity_type::EntityType>, Without<common_bevy::components::behaviour::PlayerControlled>)>,
    chunk_tasks: Res<crate::systems::actor::ChunkTaskQueue>,
    registry: Res<crate::resources::islands::Islands>,
    engagements: Query<(), With<combat::engagement::Engagement>>,
    changes: Res<crate::systems::gathering::WorldChanges>,
    settings: Res<common_bevy::settings::Settings>,
) {
    let _t = metrics.time(&m::GATHERING);
    const MB: f32 = 1_048_576.0;
    metrics.record(&m::LOADED_HEXES, map.len() as f32);
    metrics.record(&m::PLAYERS, lobby.len() as f32);
    metrics.record(&m::NPCS, npc_query.iter().count() as f32);
    metrics.record(&m::ENGAGEMENTS, engagements.iter().count() as f32);
    metrics.record(&m::MEMORY, metrics::memory().working_set as f32 / MB);
    metrics.record(&m::MEMORY_MAP, map.heap_size_estimate() as f32 / MB);
    metrics.record(&m::CHUNK_IN_FLIGHT, chunk_tasks.in_flight_len() as f32);
    metrics.record(&m::CHUNK_PENDING, chunk_tasks.pending_len() as f32);
    metrics.record(&m::CHUNK_BUDGET, settings.get(common_bevy::settings::Setting::ChunkTasks) as f32);
    metrics.record(&m::CHUNK_OLDEST_WAIT, chunk_tasks.oldest_wait_ms());
    metrics.record(&m::CHANGES_HELD, changes.len() as f32);

    // The network over every connected client
    let mut total_sent = 0.0f64;
    let mut total_recv = 0.0f64;
    let mut client_count = 0u32;
    for client_id in conn.clients_id() {
        if let Ok(info) = conn.network_info(client_id) {
            total_sent += info.bytes_sent_per_second;
            total_recv += info.bytes_received_per_second;
            client_count += 1;
        }
    }
    metrics.record(&m::NET_SENT, total_sent);
    metrics.record(&m::NET_RECEIVED, total_recv);
    metrics.record(&m::NET_CLIENTS, client_count);
    metrics.record(&m::NET_ORDERED_BUFFER, conn.peak_buffer_occupancy(common::network::Channel::Ordered) * 100.0);
    metrics.record(&m::NET_ORDERED_QUEUE, conn.p95_queue_depth(|s| &s.ordered.queue) as f32);
    metrics.record(&m::NET_STREAM_BUFFER, conn.peak_buffer_occupancy(common::network::Channel::Stream) * 100.0);
    metrics.record(&m::NET_STREAM_QUEUE, conn.p95_queue_depth(|s| &s.stream.queue) as f32);

    let (islands, tiles) = registry.held();
    metrics.record(&m::ISLANDS_HELD, islands as f32);
    metrics.record(&m::TILES_HELD, tiles as f32);
}
