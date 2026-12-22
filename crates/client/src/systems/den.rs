//! Dens as the server tells of them: each stood with the cover of the
//! tiles (`cover::place_dens`), and its pieces' circles stood on the map,
//! so prediction goes round them as the server does.

use std::collections::HashMap;
use std::sync::Arc;

use bevy::prelude::*;
use common::den::Piece;
use common_bevy::{
    den::DenLook,
    message::{Do, Event},
    resources::map::Map,
    summary::mesh_region_lattice,
    summary_mesh::MeshRegionKey,
};
use qrz::{Convert, Qrz};

use crate::resources::SummaryMeshes;

/// Every den the server has told of, by the tile its pack stands on. A
/// snapshot goes to each region built, so a build reads the dens as they
/// were when it was dispatched.
#[derive(Resource, Default, Clone)]
pub struct Dens(pub Arc<HashMap<Qrz, DenLook>>);

/// Each piece of the den on `at` as `look` draws it: the piece, where its
/// origin stands along the ground from the centre of the den's tile, and
/// the tile it stands in, taken from the den's so it is exact however far
/// out the den is.
pub fn standing(at: Qrz, look: DenLook, map: &Map) -> impl Iterator<Item = (&'static Piece, Vec2, (i32, i32))> + '_ {
    let yaw = look.yaw;
    look.pieces().iter().map(move |piece| {
        let about = Vec2::from(piece.placed(yaw));
        let step: Qrz = map.convert(Vec3::new(about.x, 0.0, about.y));
        (piece, about, (at.q + step.q, at.r + step.r))
    })
}

/// The mesh region a piece standing in tile `(q, r)` is drawn with.
pub fn region_of((q, r): (i32, i32)) -> MeshRegionKey {
    let (mn, mm) = mesh_region_lattice().cell_id(q, r);
    MeshRegionKey { r: 0, mn, mm }
}

/// Takes each den the server tells of: keeps it, stands its circles on the
/// map, and has every region its pieces stood in or now stand in built
/// again, as a change to the map does.
pub fn apply(mut reader: MessageReader<Do>, map: Res<Map>, mut dens: ResMut<Dens>, mut meshes: ResMut<SummaryMeshes>) {
    for message in reader.read() {
        let Do { event: Event::Den { at, den, .. } } = message else { continue };
        let (at, den) = (*at, *den);
        let was = dens.0.get(&at).copied();
        if was == den {
            continue;
        }
        let mut next = (*dens.0).clone();
        match den {
            Some(look) => next.insert(at, look),
            None => next.remove(&at),
        };
        dens.0 = Arc::new(next);
        info!("den at ({}, {}): {den:?}", at.q, at.r);
        map.set_solids((at.q, at.r), &den.map_or(Vec::new(), |look| look.circles()));
        for look in [was, den].iter().flatten() {
            for (_, _, tile) in standing(at, *look, &map) {
                if let Some(state) = meshes.states.get_mut(&region_of(tile)) {
                    state.stale = true;
                }
            }
        }
        map.force_changed();
    }
}
