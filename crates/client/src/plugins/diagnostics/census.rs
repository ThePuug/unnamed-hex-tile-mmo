//! What each kind of thing in the scene costs the rasteriser, counted in
//! the main world: how many draws it is, how many copies those draws
//! stand for, and how many triangles reach the clipper.
//!
//! A pass timing says the frame is slow; this says which group made it
//! so. Only what the world's camera can see is counted, so the numbers move
//! as the view does. The cover is not here: its draw counts what it hands
//! the GPU as it decides it (`cover::draw::prepare_stand_draws`).

use bevy::camera::visibility::ViewVisibility;
use bevy::prelude::*;
use std::time::Duration;

use crate::plugins::cover::draw::{CardStand, ModelStand};
use crate::resources::SummaryMesh;
use common_bevy::components::Actor;

/// How often the census is retaken: as often as the metrics are
/// published. Walking every visible mesh costs real time, which is timed
/// as part of what the metrics cost.
const EVERY: Duration = Duration::from_millis(500);

/// One group's share of the scene.
#[derive(Default, Clone, Copy)]
pub struct Group {
    /// Draws: one per entity the rasteriser is handed.
    pub draws: u32,
    /// Triangles reaching the clipper.
    pub triangles: u64,
}

impl Group {
    fn add(&mut self, mesh_triangles: u64) {
        self.draws += 1;
        self.triangles += mesh_triangles;
    }
}

/// The scene split by what the group is, as of the last census.
#[derive(Resource, Default)]
pub struct RenderCensus {
    pub terrain: Group,
    pub actors: Group,
    /// Everything else drawn: the sky dome, the water plane, the sun and
    /// moon discs.
    pub other: Group,
}

/// A mesh's triangles, indexed or not. A mesh whose asset has not
/// arrived counts nothing rather than guessing.
fn triangles_of(mesh: &Mesh) -> u64 {
    match mesh.indices() {
        Some(indices) => indices.len() as u64 / 3,
        None => mesh.count_vertices() as u64 / 3,
    }
}

/// Retake the census over every mesh a camera can see, grouped by what
/// the entity is: its own marker, or the nearest ancestor's for the
/// parts an actor is built from.
#[allow(clippy::type_complexity)]
pub fn take_census(
    mut census: ResMut<RenderCensus>,
    timers: Res<crate::resources::Metrics>,
    time: Res<Time>,
    mut due: Local<Duration>,
    meshes: Res<Assets<Mesh>>,
    drawn: Query<(Entity, &Mesh3d, &ViewVisibility, Option<&SummaryMesh>), (Without<ModelStand>, Without<CardStand>)>,
    parents: Query<&ChildOf>,
    actors: Query<(), With<Actor>>,
) {
    *due = due.saturating_sub(time.delta());
    if !due.is_zero() {
        return;
    }
    *due = EVERY;
    let _t = timers.time(&common::metrics::client::CENSUS);

    let mut next = RenderCensus::default();
    for (entity, mesh, visible, summary) in &drawn {
        if !visible.get() {
            continue;
        }
        let Some(triangles) = meshes.get(&mesh.0).map(triangles_of) else { continue };
        match summary {
            Some(_) => next.terrain.add(triangles),
            None if under_actor(entity, &parents, &actors) => next.actors.add(triangles),
            None => next.other.add(triangles),
        }
    }
    *census = next;
}

/// Whether this entity is an actor or hangs under one: a worn piece and
/// a rig's parts are separate meshes, and the actor is what they cost.
fn under_actor(entity: Entity, parents: &Query<&ChildOf>, actors: &Query<(), With<Actor>>) -> bool {
    if actors.contains(entity) {
        return true;
    }
    parents.iter_ancestors(entity).any(|a| actors.contains(a))
}
