//! Bridges as they stand: each the server told of ([`Place::Bridge`]) with anything built is one
//! model for its number of spans, stretched to end where the bridge does, its towers, its cables
//! and its spans shown as far as they are built, near and far alike, and what is planned or being
//! built of it as a ghost (`raising`). Its deck comes with the tiles, which this knows nothing of.

use std::collections::{HashMap, HashSet};

use bevy::{prelude::*, world_serialization::WorldAssetRoot};
use common::building::Raised;
use common_bevy::{
    bridge::{Bridge, Piece},
    components::{heading::Heading, position::Position},
    place::Place,
    resources::map::Map,
};
use qrz::{Convert, Qrz};

use crate::{
    resources::RenderOrigin,
    systems::{ghost::Ghost, places::Places, raising::{Shown, Unbuilt}},
};

/// How many spans there is a model for, fewest and most, and how long a span of one is, in world
/// units: three tiles.
const MODELS: (u8, u8) = (7, 20);
const SPAN: f32 = 3.0 * 1.732_050_8;

/// What stands under a deck where the ground is close below it: a tile's worth.
const CRIB: &str = "models/bridge-crib.glb";

/// A bridge standing: its model's root.
#[derive(Component)]
pub struct BridgeStand;

/// The span of a bridge a crib of it stands under.
#[derive(Component)]
pub struct Crib(u8);

struct Standing {
    root: Entity,
    bridge: Bridge,
    /// The pieces not built yet that are drawn, each with its ghost
    unbuilt: Vec<(Piece, Ghost)>,
    /// Whether what is shown of it is as the two above say
    shown: bool,
}

/// Every bridge standing, by the tile it is told about.
#[derive(Resource, Default)]
pub struct Bridges(HashMap<Qrz, Standing>);

/// What one at `position` facing `heading` builds next and of which bridge, by the tile it is
/// told about, as the server finds it.
pub fn next(places: &Places, map: &Map, position: &Position, heading: Heading) -> Option<(Qrz, Piece)> {
    let floor = map.stood(position.reached(map))?;
    places.0.iter().find_map(|(&at, place)| {
        let Place::Bridge(bridge) = place else { return None };
        if !common::grid::walked(floor.z, at.z) {
            return None;
        }
        let from: Vec3 = map.convert(Qrz { z: 0, ..position.tile - at });
        Some((at, bridge.next((from + position.offset).xz(), heading.to_world_dir())?))
    })
}

/// How many spans the model of `bridge` has.
fn model(bridge: &Bridge) -> u8 {
    bridge.spans.clamp(MODELS.0, MODELS.1)
}

/// Where the model of `bridge`, told about `at`, stands: from its first end toward its other, which
/// is ahead of it, as long as it is.
fn pose(at: Qrz, bridge: &Bridge, map: &Map, origin: &RenderOrigin) -> Transform {
    let (long, way) = bridge.runs();
    let up = common_bevy::surface::height_y(bridge.ground.above(0));
    Transform {
        translation: origin.render_tile(map, Qrz { z: 0, ..at }) + Vec3::new(bridge.ends[0].x, up, bridge.ends[0].y),
        rotation: Quat::from_rotation_y((-way.x).atan2(-way.y)),
        scale: Vec3::new(1.0, 1.0, long / (f32::from(model(bridge)) * SPAN)),
    }
}

/// Which parts of the model of `bridge` show, by their names: each tower that stands, once both
/// do the cables and what of the deck lies on the land, which hangs from them, and each span laid.
fn shows(bridge: &Bridge, part: &str) -> Option<bool> {
    if part == "cable" {
        return Some(bridge.built.hung());
    }
    let (what, nth) = part.split_once('-')?;
    let nth: u8 = nth.parse().ok()?;
    match what {
        "tower" => Some(bridge.built.stands(nth.into())),
        "span" if bridge.over >> nth & 1 == 1 => Some(bridge.built.spans >> nth & 1 == 1),
        "span" => Some(bridge.built.hung()),
        _ => None,
    }
}

/// How the part of the name `part` of the model of `bridge` is drawn, with `unbuilt` of it to come:
/// solid, as a ghost, or not at all; none where it is no part.
fn drawn(bridge: &Bridge, unbuilt: &[(Piece, Ghost)], part: &str) -> Option<(bool, Option<Ghost>)> {
    if shows(bridge, part)? {
        return Some((true, None));
    }
    let with = |piece: Piece| Bridge { built: bridge.built.with(piece), ..bridge.clone() };
    let ghost = unbuilt.iter().find(|(piece, _)| shows(&with(*piece), part) == Some(true)).map(|(_, ghost)| *ghost);
    Some((ghost.is_some(), ghost))
}

/// Stands each bridge begun, and each a piece of is planned or being built, and shows of it what
/// is built, and what is not yet as a ghost; takes away what is no more.
#[allow(clippy::too_many_arguments)]
pub fn stand(
    mut commands: Commands,
    places: Res<Places>,
    unbuilt: Res<Unbuilt>,
    map: Res<Map>,
    origin: Res<RenderOrigin>,
    asset_server: Res<AssetServer>,
    mut bridges: ResMut<Bridges>,
    stands: Query<Entity, With<BridgeStand>>,
    children: Query<&Children>,
    names: Query<&Name>,
    cribs: Query<&Crib>,
) {
    let coming = |at: Qrz| unbuilt.sites.iter().filter(move |(site, _)| site.at == (at.q, at.r)).filter_map(|(site, ghost)| match (site.what, ghost) {
        (Raised::Piece(piece), Shown::Ghost(ghost)) => Some((piece, *ghost)),
        _ => None,
    }).collect::<Vec<_>>();
    let wanted: HashMap<Qrz, &Bridge> = places
        .0
        .iter()
        .filter_map(|(&at, place)| if let Place::Bridge(bridge) = place { Some((at, bridge)) } else { None })
        .filter(|(at, bridge)| bridge.built.begun() || !coming(*at).is_empty())
        .collect();
    bridges.0.retain(|at, standing| wanted.get(at).is_some_and(|bridge| (bridge.ends, bridge.spans) == (standing.bridge.ends, standing.bridge.spans)));
    let kept: HashSet<Entity> = bridges.0.values().map(|standing| standing.root).collect();
    for gone in stands.iter().filter(|root| !kept.contains(root)) {
        commands.entity(gone).despawn();
    }
    for (at, bridge) in wanted {
        let coming = coming(at);
        let standing = bridges.0.entry(at).or_insert_with(|| {
            let pose = pose(at, bridge, &map, &origin);
            let root = commands.spawn((BridgeStand, Name::new("bridge"), WorldAssetRoot(asset_server.load(GltfAssetLabel::Scene(0).from_asset(format!("models/bridge-{}.glb", model(bridge))))), pose, Visibility::Hidden)).id();
            let (into, middle) = (pose.compute_affine().inverse(), origin.render_tile(&map, Qrz { z: 0, ..at }));
            for &(q, r, span) in &bridge.cribs {
                let (x, z) = common_bevy::geometry::flat_top_tile_center(q.into(), r.into(), 1.0);
                let foot = into.transform_point3(Vec3::new(middle.x + x, pose.translation.y, middle.z + z));
                commands.spawn((Crib(span), WorldAssetRoot(asset_server.load(GltfAssetLabel::Scene(0).from_asset(CRIB))), Transform::from_translation(foot), Visibility::Hidden, ChildOf(root)));
            }
            info!("bridge at ({}, {}): {} spans, {:.0} long", at.q, at.r, bridge.spans, bridge.runs().0);
            Standing { root, bridge: bridge.clone(), unbuilt: Vec::new(), shown: false }
        });
        if standing.bridge != *bridge || standing.unbuilt != coming {
            (standing.bridge, standing.unbuilt, standing.shown) = (bridge.clone(), coming, false);
        }
        if standing.shown {
            continue;
        }
        let mut parts = 0;
        for part in children.iter_descendants(standing.root) {
            let look = match (cribs.get(part), names.get(part)) {
                (Ok(crib), _) => drawn(bridge, &standing.unbuilt, &format!("span-{}", crib.0)),
                (_, Ok(name)) => drawn(bridge, &standing.unbuilt, name).inspect(|_| parts += 1),
                _ => None,
            };
            let Some((seen, ghost)) = look else { continue };
            let mut part = commands.entity(part);
            part.insert(if seen { Visibility::Inherited } else { Visibility::Hidden });
            match ghost {
                Some(ghost) => part.insert(ghost),
                None => part.remove::<Ghost>(),
            };
        }
        // Its model is there once its parts are
        if parts > 0 {
            commands.entity(standing.root).insert(Visibility::Inherited);
            standing.shown = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bridge's model stands from its one end to its other, whichever way it runs, its deck where
    /// the ground of its level is.
    #[test]
    fn a_bridge_ends_where_it_does() {
        let map = Map::new(qrz::Map::new(common::grid::HEX_RADIUS, common::grid::RISE));
        let origin = RenderOrigin::default();
        let at = Qrz { q: 5, r: -9, z: 14 };
        for turn in 0..12 {
            let way = Vec2::from_angle(turn as f32 * 0.55);
            let bridge = Bridge { ends: [Vec2::new(0.3, -0.5), Vec2::new(0.3, -0.5) + way * 53.0], ground: 14.into(), spans: 10, over: 0b1111_1110, built: Default::default(), cribs: Vec::new() };
            let pose = pose(at, &bridge, &map, &origin);
            let middle = origin.render_tile(&map, Qrz { z: 0, ..at });
            for (k, end) in bridge.ends.iter().enumerate() {
                let stands = pose.transform_point(Vec3::new(0.0, 0.0, -(k as f32) * 10.0 * SPAN));
                assert!((stands.xz() - middle.xz() - *end).length() < 1e-3, "end {k} at {stands:?}");
            }
            let floor = common_bevy::systems::movement::surface_y(middle.xz(), Qrz { z: 14, ..at }, &map);
            assert!((pose.translation.y - floor).abs() < 1e-3, "its deck at {} over ground at {floor}", pose.translation.y);
        }
    }

    /// What is built shows, and once both towers stand the cables and what lies on the land.
    #[test]
    fn a_bridge_shows_as_far_as_it_is_built() {
        let shown = |towers: u8, spans: u32| {
            let bridge = Bridge { ends: [Vec2::ZERO, Vec2::X], ground: 0.into(), spans: 8, over: 0b0111_1110, built: common_bevy::bridge::Built { towers, spans }, cribs: Vec::new() };
            let mut shown: Vec<String> = ["tower-0", "tower-1", "cable", "planks"].map(String::from).into_iter().chain((0..8).map(|k| format!("span-{k}"))).collect();
            shown.retain(|part| shows(&bridge, part) == Some(true));
            shown.join(" ")
        };
        assert_eq!(shown(0, 0), "");
        assert_eq!(shown(0b01, 0), "tower-0");
        assert_eq!(shown(0b10, 0), "tower-1");
        assert_eq!(shown(0b11, 0), "tower-0 tower-1 cable span-0 span-7");
        assert_eq!(shown(0b11, 0b0100_0110), "tower-0 tower-1 cable span-0 span-1 span-2 span-6 span-7");
    }

    /// What is planned or being built is a ghost, with all that comes with it, and what stands is not.
    #[test]
    fn what_is_not_built_yet_is_a_ghost() {
        let bridge = Bridge { ends: [Vec2::ZERO, Vec2::X], ground: 0.into(), spans: 8, over: 0b0111_1110, built: common_bevy::bridge::Built { towers: 0b01, spans: 0 }, cribs: Vec::new() };
        let rising = [(Piece::Tower(1), Ghost::Rising)];
        for (part, look) in [("tower-0", (true, None)), ("tower-1", (true, Some(Ghost::Rising))), ("cable", (true, Some(Ghost::Rising))), ("span-0", (true, Some(Ghost::Rising))), ("span-3", (false, None))] {
            assert_eq!(drawn(&bridge, &rising, part), Some(look), "{part}");
        }
        assert_eq!(drawn(&bridge, &rising, "planks"), None);
        assert_eq!(drawn(&bridge, &[], "tower-1"), Some((false, None)));
    }
}
