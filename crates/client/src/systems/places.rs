//! The dens, hubs and bridges the server tells of, wherever they are. On the far
//! ground each den and hub stands with its island (`relief`), and a bridge stands by
//! itself near and far alike (`bridges`), the legs of its towers circles as a den's pieces are. Among the tiles a den
//! is stood with their cover (`cover::place_dens`), and its pieces'
//! circles stood on the map, so prediction goes round them as the server
//! does; a hub's tiles come with their chunks.

use std::collections::HashMap;
use std::sync::Arc;

use bevy::prelude::*;
use common::den::Piece;
use common_bevy::{
    den::DenLook,
    message::{Do, Event},
    place::Place,
    resources::map::Map,
    summary::mesh_region_lattice,
    summary_mesh::MeshRegionKey,
};
use qrz::{Convert, Qrz};

use crate::resources::SummaryMeshes;
use crate::systems::{far::Solved, relief::Reliefs};

/// Every den, hub and bridge the server has told of, by the tile it is about. A
/// snapshot goes to each region and island built, so a build reads them
/// as they were when it was dispatched.
#[derive(Resource, Default, Clone)]
pub struct Places(pub Arc<HashMap<Qrz, Place>>);

impl Places {
    /// The tiles of what the settlers of every hub are to take down.
    pub fn falls(&self) -> impl Iterator<Item = (i32, i32)> + '_ {
        self.0.iter().flat_map(|(at, place)| {
            let falls: &[(i16, i16)] = if let Place::Hub { falls, .. } = place { falls } else { &[] };
            falls.iter().map(|&(q, r)| (at.q + q as i32, at.r + r as i32))
        })
    }

    /// The dens among them, by the tile each one's pack stands on.
    pub fn dens(&self) -> impl Iterator<Item = (Qrz, DenLook)> + '_ {
        self.0.iter().filter_map(|(&at, place)| den(place).map(|look| (at, look)))
    }
}

fn den(place: &Place) -> Option<DenLook> {
    match place {
        Place::Den(look) => Some(*look),
        Place::Hub { .. } | Place::Bridge(_) => None,
    }
}

/// What stands on the ground of a hub.
fn hub(place: &Place) -> Option<&Vec<(i16, i16, common::Cover)>> {
    match place {
        Place::Hub { stands, .. } => Some(stands),
        Place::Den(_) | Place::Bridge(_) => None,
    }
}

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

/// Takes each den, hub and bridge the server tells of: keeps it and has the
/// island of a den or a hub drawn again, and for a den stands its circles on the map and
/// has every region its pieces stood in or now stand in built again, as a
/// change to the map does.
pub fn apply(
    mut reader: MessageReader<Do>,
    map: Res<Map>,
    solved: Res<Solved>,
    mut places: ResMut<Places>,
    mut meshes: ResMut<SummaryMeshes>,
    mut reliefs: ResMut<Reliefs>,
) {
    for message in reader.read() {
        let Do { event: Event::Place { at, place, .. } } = message else { continue };
        let at = *at;
        let was = places.0.get(&at).cloned();
        if was == *place {
            continue;
        }
        let held = Arc::make_mut(&mut places.0);
        match place {
            Some(place) => held.insert(at, place.clone()),
            None => held.remove(&at),
        };
        if let Some(Place::Bridge(bridge)) = place.as_ref().or(was.as_ref()) {
            map.set_solids((at.q, at.r), &if place.is_some() { bridge.legs() } else { Vec::new() });
            info!("bridge told of at ({}, {}): {}", at.q, at.r, match place { Some(_) => format!("{:?} of {} spans", bridge.built, bridge.spans), None => "gone".to_owned() });
            continue;
        }
        // What a hub is to take down stands as it did
        let [stood, stands] = [was.as_ref(), place.as_ref()].map(|place| place.and_then(hub));
        if let Some(cell) = solved.0.cell_of(at.q, at.r).filter(|_| stood.is_none() || stood != stands) {
            reliefs.redraw(cell);
        }
        let dens = [&was, place].map(|place| place.as_ref().and_then(den));
        if dens == [None, None] {
            let (tiles, falls) = if let Some(Place::Hub { stands, falls }) = place { (stands.len(), falls.len()) } else { (0, 0) };
            info!("hub at ({}, {}): {tiles} tiles, {falls} to be taken down", at.q, at.r);
            continue;
        }
        info!("den at ({}, {}): {:?}", at.q, at.r, dens[1]);
        map.set_solids((at.q, at.r), &dens[1].map_or(Vec::new(), |look| look.circles()));
        for look in dens.iter().flatten() {
            for (_, _, tile) in standing(at, *look, &map) {
                if let Some(state) = meshes.states.get_mut(&region_of(tile)) {
                    state.stale = true;
                }
            }
        }
        map.force_changed();
    }
}
