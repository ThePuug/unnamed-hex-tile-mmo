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

use super::{network_ui::NetworkMetrics, RenderCensus};

const MB: f64 = 1_048_576.0;

/// How often the metrics are published.
const EVERY: Duration = Duration::from_millis(500);

/// The span the frame time's p95 and the frames a second are taken over.
const FRAME_WINDOW: Duration = Duration::from_secs(2);

/// How long a diagnostic may go unmeasured and still be published: a pass
/// that stopped running keeps its last value in the store, which would
/// read as current.
const STALE: Duration = Duration::from_secs(1);

/// When the next publication is due, and the frames its frame time is
/// taken from.
#[derive(Resource, Default)]
pub struct Publication {
    due: Duration,
    /// When each frame of the last `FRAME_WINDOW` ended, and its time in
    /// milliseconds.
    frames: VecDeque<(Duration, f64)>,
}

impl Publication {
    fn frame_p95(&self) -> f64 {
        let mut times: Vec<f64> = self.frames.iter().map(|&(_, ms)| ms).collect();
        times.sort_by(f64::total_cmp);
        common::quantile(&times, 0.95).unwrap_or(0.0)
    }

    /// The frames kept over the time they took.
    fn fps(&self) -> f64 {
        let took: f64 = self.frames.iter().map(|&(_, ms)| ms).sum();
        if took > 0.0 { self.frames.len() as f64 * 1000.0 / took } else { 0.0 }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn publish(
    mut publication: ResMut<Publication>,
    time: Res<Time<Real>>,
    diagnostics: Res<DiagnosticsStore>,
    network: Res<NetworkMetrics>,
    metrics: Res<crate::resources::Metrics>,
    census: Res<RenderCensus>,
    lod: Res<crate::resources::LodTriangleStats>,
    map: Res<Map>,
    origin: Res<crate::resources::RenderOrigin>,
    player: Query<(&Transform, &Heading), (With<Actor>, With<PlayerControlled>)>,
    camera: Option<Res<crate::systems::camera::CameraPose>>,
    view: Query<&Transform, (With<Camera3d>, Without<crate::systems::closeup::CloseupCamera>)>,
    mut corrections: ResMut<crate::systems::movement::Corrections>,
) {
    let now = time.elapsed();
    if let Some(ms) = diagnostics.get(&FrameTimeDiagnosticsPlugin::FRAME_TIME).and_then(|d| d.value()) {
        publication.frames.push_back((now, ms));
    }
    while publication.frames.front().is_some_and(|&(at, _)| now - at > FRAME_WINDOW) {
        publication.frames.pop_front();
    }
    publication.due = publication.due.saturating_sub(time.delta());
    if !publication.due.is_zero() {
        return;
    }
    publication.due = EVERY;
    let gathering = metrics.time(&m::GATHERING);

    metrics.record(&m::FRAME_P95, publication.frame_p95());
    metrics.record(&m::FPS, publication.fps());

    let memory = metrics::memory();
    metrics.record(&m::WORKING, memory.working_set as f64 / MB);
    metrics.record(&m::COMMITTED, memory.committed as f64 / MB);
    #[cfg(all(debug_assertions, not(feature = "dynamic")))]
    super::heap::report(&metrics);

    metrics.record(&m::TILES, map.len() as f64);
    if let Ok((transform, heading)) = player.single() {
        let qrz = origin.tile_at(&map, transform.translation);
        let z = map.stood(qrz).map_or(qrz.z, |real| real.z);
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
        if let Some(floor) = map.stood(origin.tile_at(&map, eye.translation)) {
            let ground = common_bevy::systems::movement::surface_y(at.xz(), floor, &map);
            metrics.record(&m::CAM_ABOVE_GROUND, at.y - ground);
        }
    }

    metrics.record(&m::TERRAIN_TRIS, lod.total_tris as f64);
    metrics.record(&m::TERRAIN_CHUNKS, lod.mesh_count);
    metrics.record(&m::TERRAIN_ASYNC, lod.async_mesh);
    metrics.record(&m::TERRAIN_MESH_MB, lod.mesh_bytes as f64 / MB);
    for (&r, &(tris, chunks)) in &lod.per_band {
        metrics.record_in(&m::BAND_TRIS, &r.to_string(), tris as f64);
        metrics.record_in(&m::BAND_CHUNKS, &r.to_string(), chunks);
    }

    for (told, group) in [(&m::TERRAIN, &census.terrain), (&m::ACTORS, &census.actors), (&m::OTHER, &census.other)] {
        metrics.record(&told.draws, group.draws);
        metrics.record(&told.instances, group.draws);
        metrics.record(&told.triangles, group.triangles as f64);
    }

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
            } else if let Some(pass) = pass.strip_suffix("/vertex_shader_invocations") {
                metrics.record_in(&m::PASS_VERTICES, pass, value);
            }
        }
    }

    drop(gathering);
    metrics.publish(now.as_secs_f64());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(times: impl IntoIterator<Item = f64>) -> Publication {
        Publication { frames: times.into_iter().map(|ms| (Duration::ZERO, ms)).collect(), ..default() }
    }

    /// Sixty a second on a display at 165 Hz: three frames of three
    /// refreshes to one of two.
    #[test]
    fn frames_shown_for_uneven_refreshes_are_no_fewer() {
        let even = drawn([1000.0 / 60.0; 120]);
        let uneven = drawn((0..120).map(|i| [2.0, 3.0, 3.0, 3.0][i % 4] * 1000.0 / 165.0));
        assert!((uneven.fps() - even.fps()).abs() < 0.5, "{} against {}", uneven.fps(), even.fps());
        assert!(uneven.frame_p95() > even.frame_p95());
    }

    /// One frame in a hundred and twenty is none of the slowest twentieth.
    #[test]
    fn a_freeze_the_p95_passes_over_costs_frames() {
        let steady = drawn([1000.0 / 60.0; 120]);
        let froze = drawn((0..120).map(|i| if i == 60 { 100.0 } else { 1000.0 / 60.0 }));
        assert_eq!(froze.frame_p95(), steady.frame_p95());
        assert!(froze.fps() < steady.fps());
    }
}
