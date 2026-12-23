//! The far ground, drawn: every island in reach as one mesh of its own
//! tiles, its rivers and lakes a mesh beside it, thinned by how far each
//! part of it stands from the player (`common_bevy::relief`). An island's
//! tiles are read from the world as solved here and its regions ranked
//! once, off the main thread; its meshes are made again from them as the
//! tiles' edge moves a share of the way to it. Nothing of it is drawn
//! under the tiles, and round their edge it is the tiles' own surface, a
//! little under them where the two lap. Its trees are read with its tiles
//! and stand on its ground as cards, the very trees the tiles stand as
//! models inside the ring.

use std::collections::HashMap;
use std::sync::Arc;

use bevy::prelude::*;
use bevy::tasks::{block_on, futures_lite::future, AsyncComputeTaskPool, Task};
use bevy_light::NotShadowCaster;
use common::corner::Bends;
use common::grid::Ground;
use common_bevy::geometry::flat_top_tile_center;
use common_bevy::relief::{rank, Ranked, Surface};
use common_bevy::resources::map::Map;
use common_bevy::summary::{level_depth_bias, reach_wu, LOD_LEVELS, TILES_REACH_WU};
use common_bevy::summary_mesh::LevelSurface;
use world::CellId;
use qrz::Qrz;
use world::island::Cloud;

use crate::plugins::cover::{self, draw::RegionCover, CoverInstance, CoverKit, Kind};
use crate::resources::{RenderOrigin, TerrainMaterial, TerrainMaterialAsset};
use crate::systems::far::Solved;

/// The far ground's place in the ladder of levels: the one its material
/// is made for, and the one whose horizons its ground reads.
pub const LEVEL: u32 = LOD_LEVELS[1];

/// How steeply the tolerance grows with distance from the player: what
/// is smaller than this share of how far off it stands is not drawn.
/// About three pixels of a screen a thousand high.
const SLOPE: f32 = 0.002;

/// How far the tiles' edge moves before an island it crosses is drawn
/// again, and how much further for one past it, as a share of how far
/// past its nearest land may be.
const STEP_WU: f32 = 16.0;
const MOVED: f32 = 0.2;

/// How far the edge may move while an island is being drawn again, and
/// how far the player may stand from the middle of their tile.
const PAD_WU: f32 = 6.0;

/// The strip the tiles' edge stays in until an island is drawn again:
/// under its near side the tiles stand over the island, and through it
/// the island is drawn as the tiles are. The far ground begins a tile
/// under the tiles' edge (`world::update_terrain_cut`).
const STRIP_WU: (f32, f32) = (TILES_REACH_WU - 2.0 - STEP_WU - PAD_WU, TILES_REACH_WU + STEP_WU + PAD_WU);

/// How many islands are read and ranked at once.
const RANKING: usize = 4;

/// How far past an island's shore its tiles are read, in tiles: the
/// shore is told on the bent plane, a few tiles off where the tiles lie.
const PAST_SHORE: i32 = 24;

/// A far island's mesh. Its rivers and lakes are a mesh of their own, its
/// child.
#[derive(Component)]
pub struct ReliefMesh;

/// The trees of an island: the tile each stands on, by its place from the
/// island's centre, and how it stands there, from that centre.
#[derive(Default)]
struct Trees {
    tiles: Vec<(i32, i32)>,
    stand: Vec<CoverInstance>,
}

/// What an island is drawn as: its ground's mesh, its water's and its
/// trees' cards, where it has any.
struct Drawn {
    ground: Mesh,
    water: Option<Mesh>,
    trees: Option<RegionCover>,
}

/// An island of the far ground: the tile its mesh is drawn from, how far
/// its tiles are read about that, its regions once ranked and its trees,
/// what it is drawn as while that is being made, and where the tiles' edge
/// was centred, from its centre, when it was last asked for.
struct Shown {
    centre: (i32, i32),
    radius: i32,
    ranked: Option<Arc<Ranked>>,
    trees: Arc<Trees>,
    ranking: Option<Task<(Arc<Ranked>, Arc<Trees>)>>,
    meshing: Option<Task<Drawn>>,
    eye: Option<Vec2>,
    entity: Option<Entity>,
    water: Option<Entity>,
}

/// The far islands held, by their cells.
#[derive(Resource, Default)]
pub struct Reliefs {
    islands: HashMap<CellId, Shown>,
}

/// The far ground's heights as they are held: each island's own tiles,
/// read with no solve.
#[derive(Clone)]
pub struct FarGround {
    world: Arc<world::World>,
    islands: Arc<HashMap<CellId, ((i32, i32), Arc<Ranked>)>>,
}

impl FarGround {
    /// How high the ground stands at a tile, in levels: the sea's floor
    /// off every island, and unknown where the tile's island is not held
    /// yet.
    pub fn height(&self, q: i32, r: i32) -> Option<f64> {
        let Some(cell) = self.world.cell_of(q, r) else { return Some(world::island::SEA_FLOOR) };
        let (centre, ranked) = self.islands.get(&cell)?;
        Some(ranked.ground_at(q - centre.0, r - centre.1).map_or(world::island::SEA_FLOOR, |ground| ground.height()))
    }

    /// How many islands' tiles are held.
    pub fn len(&self) -> usize {
        self.islands.len()
    }
}

impl Reliefs {
    /// The far ground's heights as held now.
    pub fn ground(&self, solved: &Solved) -> FarGround {
        let islands = self.islands.iter().filter_map(|(&cell, shown)| Some((cell, (shown.centre, shown.ranked.clone()?)))).collect();
        FarGround { world: solved.0.clone(), islands: Arc::new(islands) }
    }

    /// How many islands in reach are drawn, of those whose clouds have
    /// come, and how many are being read or drawn.
    pub fn drawn(&self) -> (usize, usize) {
        (self.islands.values().filter(|shown| shown.entity.is_some()).count(), self.islands.len())
    }

    pub fn working(&self) -> usize {
        self.islands.values().filter(|shown| shown.ranking.is_some() || shown.meshing.is_some()).count()
    }

    /// Lets go of every island and its mesh: the world they were read
    /// from has changed.
    pub fn clear(&mut self, commands: &mut Commands) {
        for (_, shown) in self.islands.drain() {
            if let Some(entity) = shown.entity {
                commands.entity(entity).despawn();
            }
        }
    }
}

/// How far about its centre tile an island's tiles are read, in tiles:
/// to the furthest of its shore and a margin past it.
fn read_radius(cloud: &Cloud) -> i32 {
    let furthest = cloud.shore.iter().map(|&(x, y)| (x * x + y * y).sqrt()).fold(0.0, f64::max);
    (furthest * 2.0 / 3f64.sqrt()).ceil() as i32 + PAST_SHORE
}

/// The island of `cell` read from the world and ranked: every tile
/// within `radius` of `centre` that is the island's own, its ground and
/// the water over it, and sea for the rest; and its trees, each standing
/// on the tiles' own surface as the tiles stand it
/// (`cover::place_cover`), so its card stands where its model does.
fn read(world: &world::World, cell: CellId, centre: (i32, i32), radius: i32) -> (Ranked, Trees) {
    let mut wooded = Vec::new();
    let ranked = rank(radius, |q, r| {
        let at = (centre.0 + q, centre.1 + r);
        let tile = (world.cell_of(at.0, at.1) == Some(cell)).then(|| world.known(at.0, at.1)).flatten()?;
        if !tile.cover.is_empty() {
            wooded.push(((q, r), tile.cover));
        }
        Some((tile.ground, tile.water.map(|water| water.surface)))
    });
    let height = |q: i32, r: i32| Some(ranked.ground_at(q - centre.0, r - centre.1).unwrap_or(Ground::level(world::island::SEA_FLOOR as i32)));
    let straight = |_: i32, _: i32| Bends::default();
    let mut surface = LevelSurface::new(0, Qrz { q: centre.0, r: centre.1, z: 0 }, &height, &straight);
    let mut trees = Trees::default();
    for ((q, r), cover) in wooded {
        cover::standing_on(cover, (centre.0 + q, centre.1 + r), centre, |stood| {
            if matches!(stood.kind, Kind::Pine | Kind::Deciduous) {
                let (y, _) = surface.on((centre.0 + q, centre.1 + r), stood.at).expect("every tile about it is read, or sea");
                trees.tiles.push((q, r));
                trees.stand.push(stood.upright(y));
            }
        });
    }
    (ranked, trees)
}

/// Keeps the far ground drawn: reads and ranks each island in reach
/// whose cloud has come, nearest first, draws it, and draws it again as
/// the tiles' edge moves; an island past the reach is let go.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    mut commands: Commands,
    solved: Res<Solved>,
    mut reliefs: ResMut<Reliefs>,
    origin: Res<RenderOrigin>,
    map: Res<Map>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut terrain_material: ResMut<TerrainMaterial>,
    mut materials: ResMut<Assets<TerrainMaterialAsset>>,
    (water_material, edges): (Res<crate::plugins::water::WaterMaterial>, Res<crate::resources::EdgeCenters>),
    kit: Res<CoverKit>,
    player: Query<&Transform, With<crate::components::Viewed>>,
) {
    let Ok(player) = player.single() else { return };
    let here = origin.tile_at(&map, player.translation);
    // The centre of the tiles' edge from an island's centre: the
    // player's tile, taken as a tile difference, and how far the edge
    // lags the player.
    let stood = origin.world(player.translation).xz();
    let lag = edges.0.get(&LOD_LEVELS[0]).map_or(Vec2::ZERO, |&edge| edge - stood);
    let from = |centre: (i32, i32)| {
        let (x, z) = flat_top_tile_center(here.q - centre.0, here.r - centre.1, 1.0);
        Vec2::new(x, z) + lag
    };
    let tile_wu = 3f32.sqrt() * common::grid::HEX_RADIUS;

    // The islands in reach whose clouds have come.
    let mut wanted: HashMap<CellId, (f32, (i32, i32), i32)> = HashMap::new();
    for cell in solved.0.cells_about(here.q, here.r, common_bevy::relief::rings()) {
        let Some(cloud) = solved.0.cloud(cell) else { continue };
        let radius = read_radius(&cloud);
        let off = from(cloud.centre).length() - radius as f32 * tile_wu;
        if off <= reach_wu() {
            wanted.insert(cell, (off, cloud.centre, radius));
        }
    }
    let gone: Vec<CellId> = reliefs.islands.keys().filter(|cell| !wanted.contains_key(cell)).copied().collect();
    for cell in gone {
        if let Some(entity) = reliefs.islands.remove(&cell).and_then(|shown| shown.entity) {
            commands.entity(entity).despawn();
        }
    }

    // Each island not yet read is read and ranked, the nearest first.
    let pool = AsyncComputeTaskPool::get();
    for (&cell, &(_, centre, radius)) in &wanted {
        reliefs.islands.entry(cell).or_insert(Shown { centre, radius, ranked: None, trees: Arc::default(), ranking: None, meshing: None, eye: None, entity: None, water: None });
    }
    let mut busy = reliefs.islands.values().filter(|shown| shown.ranking.is_some()).count();
    let mut unread: Vec<(f32, CellId)> = reliefs.islands.iter().filter(|(_, shown)| shown.ranked.is_none() && shown.ranking.is_none()).map(|(&cell, _)| (wanted[&cell].0, cell)).collect();
    unread.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, cell) in unread {
        if busy >= RANKING {
            break;
        }
        busy += 1;
        let (_, centre, radius) = wanted[&cell];
        let world = solved.0.clone();
        reliefs.islands.get_mut(&cell).expect("every island wanted is held").ranking = Some(pool.spawn(async move {
            let (ranked, trees) = read(&world, cell, centre, radius);
            (Arc::new(ranked), Arc::new(trees))
        }));
    }

    for (&cell, shown) in reliefs.islands.iter_mut() {
        if let Some((ranked, trees)) = shown.ranking.as_mut().and_then(|task| block_on(future::poll_once(task))) {
            (shown.ranked, shown.trees, shown.ranking) = (Some(ranked), trees, None);
        }
        if let Some(Drawn { ground, water, trees }) = shown.meshing.as_mut().and_then(|task| block_on(future::poll_once(task))) {
            shown.meshing = None;
            let mesh = meshes.add(ground);
            let entity = match shown.entity {
                Some(entity) => {
                    commands.entity(entity).insert(Mesh3d(mesh));
                    entity
                }
                None => {
                    let entity = commands.spawn((
                        Mesh3d(mesh),
                        MeshMaterial3d(terrain_material.for_level(LEVEL, &mut materials)),
                        Transform::from_translation(origin.render_tile(&map, Qrz { q: shown.centre.0, r: shown.centre.1, z: 0 })),
                        // The land's shadows are drawn from its heights
                        // (`plugins::horizon`), never from a shadow map.
                        NotShadowCaster,
                        ReliefMesh,
                    ));
                    shown.entity = Some(entity.id());
                    entity.id()
                }
            };
            match trees {
                Some(trees) => commands.entity(entity).insert(trees),
                None => commands.entity(entity).remove::<RegionCover>(),
            };
            // Its rivers and lakes, solid as the tiles' water is at
            // their edge.
            match (shown.water, water) {
                (Some(held), Some(water)) => {
                    commands.entity(held).insert(Mesh3d(meshes.add(water)));
                }
                (Some(held), None) => {
                    commands.entity(held).despawn();
                    shown.water = None;
                }
                (None, Some(water)) => {
                    let water = commands.spawn((Mesh3d(meshes.add(water)), MeshMaterial3d(water_material.1.clone()), Transform::default(), NotShadowCaster, ChildOf(entity)));
                    shown.water = Some(water.id());
                }
                (None, None) => {}
            }
        }
        // Drawn again once the edge has moved out of the strip it was
        // drawn for, and for an island past the strip, a share of the way
        // to it besides.
        let eye = from(shown.centre);
        let off = (eye.length() - shown.radius as f32 * tile_wu - STRIP_WU.1).max(0.0);
        let moved = shown.eye.is_none_or(|was| was.distance(eye) > STEP_WU + MOVED * off);
        if let (Some(ranked), None, true) = (&shown.ranked, &shown.meshing, moved) {
            let (ranked, trees, kit, world, centre) = (ranked.clone(), shown.trees.clone(), kit.kit.clone(), solved.0.clone(), shown.centre);
            shown.eye = Some(eye);
            shown.meshing = Some(pool.spawn(async move {
                let bends = |q: i32, r: i32| world.bends(centre.0 + q, centre.1 + r);
                let relief = ranked.mesh(eye, SLOPE, STRIP_WU, &bends, &trees.tiles);
                // Each tree goes with the ground under it, where that is
                // drawn off its own height.
                let raised = trees.stand.iter().zip(&relief.raised).map(|(&tree, raised)| CoverInstance { translation: tree.translation + Vec3::Y * *raised, ..tree });
                let standing = trees.tiles.iter().copied().zip(raised);
                Drawn {
                    trees: cover::cards(standing, &kit, cell),
                    ground: ground_mesh(&relief.ground),
                    water: (!relief.water.positions.is_empty()).then(|| water_mesh(&relief.water)),
                }
            }));
        }
    }
}

/// A surface's vertices a little under where the tiles are drawn, and
/// its tops' and faces' triangles as one list.
fn sunk(surface: &Surface) -> (Vec<[f32; 3]>, Vec<u32>) {
    let bias = level_depth_bias(LEVEL);
    (surface.positions.iter().map(|&[x, y, z]| [x, y - bias, z]).collect(), [surface.indices.as_slice(), surface.faces.as_slice()].concat())
}

/// The mesh the terrain's material draws of an island's ground, morphing
/// nowhere.
fn ground_mesh(ground: &Surface) -> Mesh {
    let (positions, indices) = sunk(ground);
    crate::systems::world::build_bevy_mesh(&positions, &ground.normals, &[], &indices, true)
}

/// The mesh the water's material draws of an island's rivers and lakes:
/// how each vertex stands by a fall, and no course, which is told only as
/// far as the tiles go.
fn water_mesh(water: &Surface) -> Mesh {
    let (positions, indices) = sunk(water);
    crate::systems::world::build_bevy_mesh(&positions, &water.normals, &[], &indices, false)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, water.falls.clone())
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, vec![[0.0f32; 2]; water.positions.len()])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An island's trees are its tiles' own, every one of them, each on the
    /// tile it grows on and no higher or lower than a walk from its middle.
    #[test]
    fn an_island_stands_the_trees_of_its_tiles() {
        let world = world::World::new(world::WORLD_SEED);
        let haven = common_bevy::haven::launch();
        let cell = world.cell_of(haven.q, haven.r).expect("the haven stands on an island");
        let centre = world.cloud(cell).expect("its cloud").centre;
        let (_, trees) = read(&world, cell, centre, 80);
        let mut grown = 0;
        for q in -80..=80i32 {
            for r in (-80).max(-80 - q)..=80.min(80 - q) {
                let (q, r) = (centre.0 + q, centre.1 + r);
                if world.cell_of(q, r) == Some(cell) {
                    grown += world.tile(q, r).cover.filled().filter(|(_, growth)| *growth != common::Content::Brush).count();
                }
            }
        }
        assert!(grown > 0 && trees.stand.len() == grown && trees.tiles.len() == grown, "{} trees stand of {grown}", trees.stand.len());
        for (&(q, r), tree) in trees.tiles.iter().zip(&trees.stand) {
            let (x, z) = flat_top_tile_center(q, r, 1.0);
            let ground = common_bevy::surface::height_y(world.tile(centre.0 + q, centre.1 + r).ground.above(0));
            assert!(tree.translation.xz().distance(Vec2::new(x, z)) < 1.0, "a tree of ({q}, {r}) off its tile");
            assert!((tree.translation.y - ground).abs() <= common::grid::RISE as f32, "a tree at ({q}, {r}) stands {} over its ground", tree.translation.y - ground);
        }
    }

    /// An island's tiles are read far enough out to hold all its land:
    /// the rim of what is read is sea.
    #[test]
    fn an_island_is_read_past_its_shore() {
        let world = world::World::new(world::WORLD_SEED);
        let haven = common_bevy::haven::launch();
        for cell in world.cells_about(haven.q, haven.r, 2) {
            let cloud = world.cloud(cell).expect("a cell that seats an island has a cloud");
            let radius = read_radius(&cloud);
            let rim = (0..radius).flat_map(|k| [(radius - k, -radius), (radius, k - radius), (k, radius - k), (k - radius, radius), (-radius, radius - k), (-k, k - radius)]);
            for (q, r) in rim.map(|(q, r)| (cloud.centre.0 + q, cloud.centre.1 + r)) {
                let land = world.cell_of(q, r) == Some(cell) && world.tile(q, r).ground.z >= 0;
                assert!(!land, "land of {cell:?} at ({q}, {r}), at the rim of what is read");
            }
        }
    }
}
