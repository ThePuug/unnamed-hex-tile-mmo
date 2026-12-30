//! What is not built yet, drawn where it will stand: a ghost of the thing a
//! player is choosing to build, where it would go ([`Ghost::Planned`]), and
//! one of each thing anyone in sight has placed, at work on it or not
//! ([`Ghost::Rising`]). A thing being taken down, or chosen to be, stands as it
//! is with a red line round it ([`Line::Falls`]). What shows a work stays until
//! what is drawn is as the work leaves it, so nothing is ever between the two,
//! and goes where the work is broken off.
//! A piece of a bridge is drawn by the bridge's own model (`bridges::stand`).

use std::time::Duration;

use bevy::{light::NotShadowCaster, prelude::*};
use common::building::{self, Raised, Site};
use common::gathering::Activity;
use common_bevy::{place::Place, resources::map::Map};

use crate::{
    plugins::{
        cel::{Cel, CelMaterial},
        cover::{self, outline::{Line, Ways}, turn_yaw, CoverKit, Kind},
        horizon::HorizonCells,
    },
    resources::{RenderOrigin, SummaryMeshes},
    systems::{building::BuildPanel, gathering::{Gathering, Placed}, ghost::Ghost, places::{region_of, Places}},
};

/// How long after a work ends its ghost waits to hear that it is done,
/// and once it is, at the most, for that to be drawn.
const HEARD: Duration = Duration::from_millis(300);
const DRAWN: Duration = Duration::from_secs(3);

/// How a thing shows that is not built yet, or is on its way down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    Ghost(Ghost),
    Falls,
}

/// Everything not built yet or on its way down, each with how it shows.
#[derive(Resource, Default)]
pub struct Unbuilt {
    pub sites: Vec<(Site, Shown)>,
    /// Each work seen, by who is at it, and when it ended where it has.
    works: Vec<(Entity, (Site, Shown), Option<Duration>)>,
}

/// The model a thing on a tile of its own stands as; none for a piece of a bridge.
fn kind(what: Raised) -> Option<Kind> {
    match what {
        Raised::Construct(construct) => Some(cover::built(construct)),
        Raised::Fixture(fixture) => Some(Kind::Raised(fixture, 0)),
        Raised::Piece(_) => None,
    }
}

/// Whether what `site` is of stands there as the server says.
fn stands(site: Site, map: &Map, places: &Places) -> bool {
    let cover = map.cover_at(site.at.0, site.at.1);
    match site.what {
        Raised::Construct(construct) => building::standing(cover) == Some(construct),
        Raised::Fixture(fixture) => building::fixture(cover) == Some(fixture),
        Raised::Piece(piece) => places.0.iter().any(|(at, place)| matches!(place, Place::Bridge(bridge) if (at.q, at.r) == site.at && bridge.built.with(piece) == bridge.built)),
    }
}

/// Whether what `site` is of is drawn there: its region built since with it on
/// its tile. A bridge is drawn as soon as it is told of.
fn drawn(site: Site, meshes: &SummaryMeshes) -> bool {
    let Some(kind) = kind(site.what) else { return true };
    let region = region_of(site.at);
    let origin = region.origin();
    let middle = Vec2::from(common_bevy::geometry::flat_top_tile_center(site.at.0 - origin.q, site.at.1 - origin.r, 1.0));
    meshes.states.get(&region).is_some_and(|state| state.models_spawned && state.cover.iter().any(|stood| stood.kind == kind && stood.translation.xz().distance(middle) < 0.5))
}

/// Finds what is not built yet and what is on its way down: what the player is choosing or has just
/// asked to build or take down, and what each in sight is at work on.
pub fn find(
    mut unbuilt: ResMut<Unbuilt>,
    panel: Res<BuildPanel>,
    map: Res<Map>,
    places: Res<Places>,
    meshes: Res<SummaryMeshes>,
    time: Res<Time<Real>>,
    workers: Query<(Entity, Option<&Gathering>, Option<&Placed>), Or<(With<Gathering>, With<Placed>)>>,
) {
    let now = time.elapsed();
    let at_work = |ent: Entity| workers.get(ent).ok().and_then(|(_, doing, placed)| match doing.map(|doing| doing.0).or(placed.map(|placed| Activity::Placed(placed.0)))? {
        Activity::Raise(site) | Activity::Placed(site) => Some((site, Shown::Ghost(Ghost::Rising))),
        Activity::Raze(site) => Some((site, Shown::Falls)),
        _ => None,
    });
    let mut works = unbuilt.works.clone();
    for (ent, ..) in &workers {
        if let Some(work) = at_work(ent).filter(|&work| !works.iter().any(|&(who, of, ended)| (who, of, ended) == (ent, work, None))) {
            works.push((ent, work, None));
        }
    }
    works.retain_mut(|(ent, work, ended)| {
        if ended.is_none() && at_work(*ent) == Some(*work) {
            return true;
        }
        let since = now.saturating_sub(*ended.get_or_insert(now));
        let (site, raises) = (work.0, work.1 != Shown::Falls);
        let done = stands(site, &map, &places) == raises;
        if done { drawn(site, &meshes) != raises && since < DRAWN } else { since < HEARD }
    });
    let mut sites: Vec<(Site, Shown)> = Vec::new();
    for site in works.iter().map(|&(_, work, _)| work).chain(panel.site(now)) {
        if !sites.iter().any(|(of, _)| *of == site.0) {
            sites.push(site);
        }
    }
    if unbuilt.sites != sites || unbuilt.works != works {
        (unbuilt.sites, unbuilt.works) = (sites, works);
    }
}

/// What shows a thing on a tile of its own that is not built yet or on its way
/// down.
#[derive(Component)]
pub struct Showing(Site, Shown);

/// Stands the ghost of each thing to come that has a tile of its own, as it will
/// stand, and draws a line round each to go; and takes away both where they are
/// no more to be.
pub fn stand(
    mut commands: Commands,
    unbuilt: Res<Unbuilt>,
    map: Res<Map>,
    origin: Res<RenderOrigin>,
    kit: Option<Res<CoverKit>>,
    horizon: Res<HorizonCells>,
    mut materials: ResMut<Assets<CelMaterial>>,
    mut white: Local<Option<Handle<CelMaterial>>>,
    lines: Option<Res<Ways>>,
    standing: Query<(Entity, &Showing)>,
) {
    for (ent, Showing(site, shown)) in &standing {
        if !unbuilt.sites.contains(&(*site, *shown)) {
            commands.entity(ent).despawn();
        }
    }
    let Some((kit, lines)) = kit.zip(lines) else { return };
    for &(site, shown) in unbuilt.sites.iter().filter(|(site, shown)| !standing.iter().any(|(_, Showing(of, is))| (of, is) == (site, shown))) {
        let Some((kind, (tile, _))) = kind(site.what).zip(map.get_by_qr(site.at.0, site.at.1)) else { continue };
        // The model that stands on the tile, as it is drawn once it does
        let variation = if matches!(site.what, Raised::Fixture(_)) { building::variation(site.at) } else { 0 };
        let Some((mesh, scale)) = kit.kit.model(kind, variation) else { continue };
        // Its colours are its mesh's own
        let white = white.get_or_insert_with(|| materials.add(CelMaterial { base: StandardMaterial::default(), extension: Cel::solid(&horizon) }));
        let up = common_bevy::systems::movement::surface_y_from(tile, Vec2::ZERO, tile, &map);
        let stands = Transform {
            translation: origin.render_tile(&map, tile) + Vec3::Y * up,
            // An instance's turn runs the other way about the vertical
            rotation: Quat::from_rotation_y(-turn_yaw(site.turn)),
            scale: Vec3::splat(scale),
        };
        let thing = commands.spawn((Showing(site, shown), stands, Visibility::default())).id();
        match shown {
            Shown::Ghost(ghost) => drop(commands.entity(thing).insert((ghost, Mesh3d(mesh), MeshMaterial3d(white.clone()), NotShadowCaster))),
            Shown::Falls => lines.draw(&mut commands, thing, &mesh, Line::Falls),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use common::building::{Construct, Kind as Built};
    use common_bevy::components::entity_type::{decorator::Decorator, EntityType};
    use qrz::Qrz;

    const RISING: Shown = Shown::Ghost(Ghost::Rising);

    /// The ghost of what is placed stays where it was put, worked on or not, a
    /// moment after it is let go, and once the thing stands until it is
    /// drawn.
    #[test]
    fn a_ghost_gives_way_to_the_thing_itself() {
        let mut app = App::new();
        let map = Map::new(qrz::Map::new(1.0, 0.8));
        let tile = Qrz { q: 2, r: -1, z: 3 };
        map.insert(tile, EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: true }));
        app.insert_resource(map.clone()).insert_resource(Time::<Real>::default());
        app.init_resource::<Unbuilt>().init_resource::<BuildPanel>().init_resource::<Places>().init_resource::<SummaryMeshes>();
        let construct = Construct { kind: Built::Blockade, of: common::Material::Softwood };
        let site = Site { at: (2, -1), turn: 0, what: Raised::Construct(construct) };
        let builder = app.world_mut().spawn(Gathering(Activity::Raise(site))).id();
        let find = |app: &mut App, ms: u64| {
            app.world_mut().resource_mut::<Time<Real>>().advance_by(Duration::from_millis(ms));
            app.world_mut().run_system_once(super::find).unwrap();
            app.world().resource::<Unbuilt>().sites.clone()
        };
        assert_eq!(find(&mut app, 0), vec![(site, RISING)]);
        assert_eq!(find(&mut app, 60_000), vec![(site, RISING)]);
        app.world_mut().entity_mut(builder).remove::<Gathering>().insert(Placed(site));
        assert_eq!(find(&mut app, 60_000), vec![(site, RISING)], "broken off, it waits where it was placed");
        app.world_mut().entity_mut(builder).remove::<Placed>();
        assert_eq!(find(&mut app, 0).len(), 1);
        assert_eq!(find(&mut app, 400), vec![], "let go, it is gone");

        app.world_mut().entity_mut(builder).insert(Gathering(Activity::Raise(site)));
        find(&mut app, 0);
        app.world_mut().entity_mut(builder).remove::<Gathering>();
        map.insert(tile, EntityType::Decorator(Decorator { cover: construct.raised(common::Cover::NONE).unwrap(), is_solid: true }));
        find(&mut app, 0);
        assert_eq!(find(&mut app, 1_000).len(), 1, "it stands and is not drawn yet");
        assert_eq!(find(&mut app, 5_000), vec![]);

        // Taken down, it shows so, and once it is gone no more
        app.world_mut().entity_mut(builder).insert(Gathering(Activity::Raze(site)));
        assert_eq!(find(&mut app, 0), vec![(site, Shown::Falls)]);
        app.world_mut().entity_mut(builder).remove::<Gathering>();
        assert_eq!(find(&mut app, 0).len(), 1);
        assert_eq!(find(&mut app, 400), vec![], "broken off, what stands is drawn as it stands");
        app.world_mut().entity_mut(builder).insert(Gathering(Activity::Raze(site)));
        find(&mut app, 0);
        app.world_mut().entity_mut(builder).remove::<Gathering>();
        map.insert(tile, EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: true }));
        assert_eq!(find(&mut app, 0), vec![], "gone, and drawn no more");
    }
}
