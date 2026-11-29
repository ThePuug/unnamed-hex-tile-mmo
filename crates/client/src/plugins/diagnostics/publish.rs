//! The client's publication, twice a second, to
//! `common::metrics::CLIENT_GROUP`, whether or not anything is listening:
//! the console's client page and the `metrics` CLI read it there.
//!
//! A system records its own metrics as it runs
//! (`crate::resources::Metrics`); what is read from elsewhere only for
//! the metrics, the frame, the process, the player's place, the scene,
//! the engine's diagnostics, is gathered here as a publication falls due.

use std::{collections::VecDeque, time::Duration};

use bevy::{
    diagnostic::{DiagnosticsStore, EntityCountDiagnosticsPlugin, FrameTimeDiagnosticsPlugin},
    prelude::*,
};
use common::metrics::{self, client as m};
use common_bevy::{
    components::{behaviour::PlayerControlled, heading::Heading, Actor},
    resources::map::Map,
};
use qrz::Convert;

use super::{network_ui::NetworkMetrics, RenderCensus};

const MB: f64 = 1_048_576.0;

/// How often the metrics are published.
const EVERY: Duration = Duration::from_millis(500);

/// The span the frame time's p95 is taken over.
const FRAME_WINDOW_SECS: f64 = 2.0;

/// How long a diagnostic may go unmeasured and still be published: a pass
/// that stopped running keeps its last value in the store, which would
/// read as current.
const STALE: Duration = Duration::from_secs(1);

/// When the next publication is due, and the frames its frame time is
/// taken from.
#[derive(Resource, Default)]
pub struct Publication {
    due: Duration,
    /// Each frame's time and when it ended, for the last
    /// `FRAME_WINDOW_SECS`.
    frames: VecDeque<(f64, f64)>,
}

impl Publication {
    fn frame_p95(&self) -> f64 {
        let mut times: Vec<f64> = self.frames.iter().map(|&(_, ms)| ms).collect();
        times.sort_by(f64::total_cmp);
        common::quantile(&times, 0.95).unwrap_or(0.0)
    }
}

#[allow(clippy::too_many_arguments)]
pub fn publish(
    mut publication: ResMut<Publication>,
    time: Res<Time>,
    diagnostics: Res<DiagnosticsStore>,
    network: Res<NetworkMetrics>,
    metrics: Res<crate::resources::Metrics>,
    census: Res<RenderCensus>,
    cover: Res<crate::plugins::cover::CoverDraws>,
    lod: Res<crate::resources::LodTriangleStats>,
    summaries: Res<crate::resources::SummaryCache>,
    map: Res<Map>,
    origin: Res<crate::resources::RenderOrigin>,
    player: Query<(&Transform, &Heading), (With<Actor>, With<PlayerControlled>)>,
    camera: Option<Res<crate::systems::camera::CameraPose>>,
    view: Query<&Transform, (With<Camera3d>, Without<crate::systems::closeup::CloseupCamera>)>,
    mut corrections: ResMut<crate::systems::movement::Corrections>,
) {
    let now = time.elapsed_secs_f64();
    if let Some(ms) = diagnostics.get(&FrameTimeDiagnosticsPlugin::FRAME_TIME).and_then(|d| d.value()) {
        publication.frames.push_back((now, ms));
    }
    while publication.frames.front().is_some_and(|&(at, _)| at < now - FRAME_WINDOW_SECS) {
        publication.frames.pop_front();
    }
    publication.due = publication.due.saturating_sub(time.delta());
    if !publication.due.is_zero() {
        return;
    }
    publication.due = EVERY;
    let gathering = metrics.time(&m::GATHERING);

    let p95 = publication.frame_p95();
    metrics.record(&m::FRAME_P95, p95);
    metrics.record(&m::FPS, if p95 > 0.0 { 1000.0 / p95 } else { 0.0 });

    let memory = metrics::memory();
    metrics.record(&m::WORKING, memory.working_set as f64 / MB);
    metrics.record(&m::COMMITTED, memory.committed as f64 / MB);
    #[cfg(debug_assertions)]
    super::heap::report(&metrics);

    metrics.record(&m::TILES, map.len() as f64);
    if let Ok((transform, heading)) = player.single() {
        let qrz: qrz::Qrz = map.convert(origin.world(transform.translation));
        let z = map.get_by_qr(qrz.q, qrz.r).map_or(qrz.z, |(real, _)| real.z);
        let (wx, wy) = common::hex_to_world(qrz.q, qrz.r);
        metrics.record(&m::Q, qrz.q);
        metrics.record(&m::R, qrz.r);
        metrics.record(&m::Z, z);
        metrics.record(&m::WX, wx);
        metrics.record(&m::WY, wy);
        metrics.record(&m::HEADING, heading.degrees());
    }
    if let Some(camera) = &camera {
        let (sin, cos) = camera.pose.yaw.sin_cos();
        metrics.record(&m::YAW, camera.pose.yaw.to_degrees());
        metrics.record(&m::CAM_ELEVATION, camera.pose.elevation.to_degrees());
        metrics.record(&m::CAM_FOV, camera.pose.fov.to_degrees());
        metrics.record(&m::CAM_REACH, camera.pose.reach);
        metrics.record(&m::CAM_CLEARANCE, camera.clearance);
        metrics.record(&m::CAM_CLIMB, camera.climb.to_degrees());
        metrics.record(&m::CAM_RISE_BEHIND, camera.tilt.dot(Vec2::new(sin, cos)).atan().to_degrees());
    }
    if let Ok(eye) = view.single() {
        let at = origin.world(eye.translation);
        let under: qrz::Qrz = map.convert(at);
        if let Some((floor, _)) = map.get_by_qr(under.q, under.r) {
            let ground = common_bevy::systems::movement::surface_y(at.xz(), floor, &map);
            metrics.record(&m::CAM_ABOVE_GROUND, at.y - ground);
        }
    }

    metrics.record(&m::TERRAIN_TRIS, lod.total_tris as f64);
    metrics.record(&m::TERRAIN_CHUNKS, lod.mesh_count);
    metrics.record(&m::TERRAIN_ASYNC, lod.async_mesh);
    metrics.record(&m::TERRAIN_MESH_MB, lod.mesh_bytes as f64 / MB);
    for (level, regions) in summaries.held() {
        metrics.record_in(&m::SUMMARY_REGIONS, &level.to_string(), regions as f64);
    }
    for (&r, &(tris, chunks)) in &lod.per_band {
        metrics.record_in(&m::BAND_TRIS, &r.to_string(), tris as f64);
        metrics.record_in(&m::BAND_CHUNKS, &r.to_string(), chunks);
    }

    metrics.record(&m::MODELS, cover.model_instances);
    metrics.record(&m::MODEL_DRAWS, cover.models);
    metrics.record(&m::CARDS, cover.card_instances);
    metrics.record(&m::CARD_DRAWS, cover.cards);

    for (name, group) in [("terrain", &census.terrain), ("cover", &census.cover), ("actors", &census.actors), ("other", &census.other)] {
        metrics.record_in(&m::CENSUS_DRAWS, name, group.draws);
        metrics.record_in(&m::CENSUS_INSTANCES, name, group.instances);
        metrics.record_in(&m::CENSUS_TRIANGLES, name, group.triangles as f64);
    }
    metrics.record(&m::TRIANGLES, census.total_triangles() as f64);

    // The server's corrections to the local player since the last
    // publication, read once and cleared.
    metrics.record(&m::CORRECTION, std::mem::take(&mut *corrections).furthest);

    metrics.record(&m::NET_BYTES, network.displayed_bytes_per_sec());
    metrics.record(&m::NET_MESSAGES, network.displayed_messages_per_sec());

    // The engine's own: the entities, and every render pass still being
    // measured, by its path, the encoding thread's time and the GPU's.
    for diagnostic in diagnostics.iter().filter(|d| d.measurement().is_some_and(|measured| measured.time.elapsed() < STALE)) {
        let Some(value) = diagnostic.smoothed() else { continue };
        let path = diagnostic.path().as_str();
        if diagnostic.path() == &EntityCountDiagnosticsPlugin::ENTITY_COUNT {
            metrics.record(&m::ENTITIES, value);
        } else if let Some(pass) = path.strip_prefix("render/") {
            if let Some(pass) = pass.strip_suffix("/elapsed_cpu") {
                metrics.record_in(&m::PASS_CPU, pass, value);
            } else if let Some(pass) = pass.strip_suffix("/elapsed_gpu") {
                metrics.record_in(&m::PASS_GPU, pass, value);
            }
        }
    }

    drop(gathering);
    metrics.publish(now);
}
