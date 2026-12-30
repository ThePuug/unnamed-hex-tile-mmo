//! The far ground, drawn: every island in reach as one surface of its own
//! tiles, its rivers and lakes another beside it, thinned by how far each
//! part of it stands from the player (`common_bevy::relief`). An island's
//! tiles are read from the world as solved here and its regions ranked
//! once, off the main thread; its surfaces are made again from them as the
//! tiles' edge moves a share of the way to it. A drawing of one is more
//! than a frame has time to send to the GPU, so it is cut in pieces, which
//! go up over the frames after with nothing of them shown, and takes the
//! place of the one before it once they are up. Nothing of it is drawn
//! under the tiles, and round their edge it is the tiles' own surface, a
//! little under them where the two lap. What stands on it is read with
//! its tiles and stands on its ground as cards, the very ones the
//! tiles stand as models inside the ring, but where a den or a hub the
//! server told of lies (`places`): its ground holds what stands there now.

use std::collections::HashMap;
use std::sync::Arc;

use bevy::prelude::*;
use bevy::tasks::{block_on, futures_lite::future, AsyncComputeTaskPool, Task};
use bevy_light::NotShadowCaster;
use common::corner::Bends;
use common::grid::Ground;
use common::Cover;
use common_bevy::den::{cleared_cover, cleared_ground, OPEN};
use common_bevy::geometry::flat_top_tile_center;
use common_bevy::place::Place;
use common_bevy::relief::{rank, tolerance, Column, Foothold, Ranked, Surface};
use common_bevy::resources::map::Map;
use common_bevy::summary::{level_depth_bias, reach_wu, LOD_LEVELS, TILES_REACH_WU};
use common_bevy::summary_mesh::LevelSurface;
use world::CellId;
use qrz::Qrz;
use world::island::Cloud;

use crate::plugins::cover::{self, draw::RegionCover, CoverInstance, CoverKit, Kind};
use crate::resources::{RenderOrigin, TerrainMaterial, TerrainMaterialAsset};
use crate::systems::{far::Solved, places::Places};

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

/// How far the edge may move while an island is being drawn again and its
/// pieces go up, and how far the player may stand from the middle of their
/// tile.
const PAD_WU: f32 = 9.0;

/// The strip the tiles' edge stays in until an island is drawn again:
/// under its near side the tiles stand over the island, and through it
/// the island is drawn as the tiles are. The far ground begins a tile
/// under the tiles' edge (`world::update_terrain_cut`).
const STRIP_WU: (f32, f32) = (TILES_REACH_WU - 2.0 - STEP_WU - PAD_WU, TILES_REACH_WU + STEP_WU + PAD_WU);

/// How many islands are read and ranked at once.
const RANKING: usize = 4;

/// The most that goes to the GPU of the far ground in one frame, in
/// triangles of a surface or things standing, and so the most in one piece:
/// some two megabytes of either.
const PIECE: usize = 1 << 15;

/// How far past an island's shore its tiles are read, in tiles: the
/// shore is told on the bent plane, a few tiles off where the tiles lie.
const PAST_SHORE: i32 = 24;

/// A drawing of a far island: the pieces of its ground, its water and what
/// stands on it are its children. It is hidden until all of them are up.
#[derive(Component)]
pub struct ReliefMesh;

/// What stands on an island: what each thing is on, its tile by its place
/// from the island's centre, and how it stands there, from that centre.
#[derive(Clone, Default)]
struct Standing {
    tiles: Vec<((i32, i32), Foothold)>,
    stand: Vec<CoverInstance>,
}

/// A piece of a drawing of an island: of its ground, all of its water, or
/// so many of the cards of what stands on it.
enum Piece {
    Ground(Mesh),
    Water(Mesh),
    Cover(RegionCover),
}

/// A drawing of an island on its way to the GPU: its entity, hidden, and
/// the pieces still to go up, each with how much of [`PIECE`] it is.
struct Landing {
    entity: Entity,
    pieces: Vec<(usize, Piece)>,
}

/// An island of the far ground: the tile its mesh is drawn from, its
/// regions once ranked and what the world grew on it, its next drawing
/// while that is being made and then while it goes up, where the tiles'
/// edge was centred, from its centre, when that was last asked for, none
/// where it is to be drawn again wherever that is, and the drawing shown.
struct Shown {
    centre: (i32, i32),
    ranked: Option<Arc<Ranked>>,
    standing: Arc<Standing>,
    ranking: Option<Task<(Arc<Ranked>, Arc<Standing>)>>,
    meshing: Option<Task<Vec<(usize, Piece)>>>,
    landing: Option<Landing>,
    eye: Option<Vec2>,
    entity: Option<Entity>,
}

impl Shown {
    /// Takes down every drawing of it.
    fn take_down(self, commands: &mut Commands) {
        for entity in self.entity.into_iter().chain(self.landing.map(|landing| landing.entity)) {
            commands.entity(entity).despawn();
        }
    }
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

    /// Where the rock over the highest of the tiles under the ground at a
    /// tile begins, in levels: none where nothing is hollow there, nor where
    /// the tile's island is not held yet.
    pub fn highest_roof(&self, q: i32, r: i32) -> Option<f64> {
        let (centre, ranked) = self.islands.get(&self.world.cell_of(q, r)?)?;
        Some(ranked.highest_roof(q - centre.0, r - centre.1)?.height())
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
        self.islands.values().filter(|shown| shown.ranking.is_some() || shown.meshing.is_some() || shown.landing.is_some()).count()
    }

    /// Has the island of `cell` drawn again: what stands on it changed.
    pub fn redraw(&mut self, cell: CellId) {
        if let Some(shown) = self.islands.get_mut(&cell) {
            shown.eye = None;
        }
    }

    /// Has the island of `cell` read again: its cloud changed. It stands
    /// as it was drawn until it is drawn from the new one.
    pub fn reread(&mut self, cell: CellId) {
        if let Some(shown) = self.islands.get_mut(&cell) {
            (shown.ranked, shown.ranking, shown.meshing, shown.eye) = (None, None, None, None);
        }
    }

    /// Lets go of every island and its mesh: they are another world's.
    pub fn clear(&mut self, commands: &mut Commands) {
        for (_, shown) in self.islands.drain() {
            shown.take_down(commands);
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
/// within `radius` of `centre` that is the island's own, its ground, what
/// is hollow under it and the water over each, and sea for the rest; and
/// what the world grew and built up on it.
fn read(world: &world::World, cell: CellId, centre: (i32, i32), radius: i32) -> (Ranked, Standing) {
    let (mut covered, mut beneath) = (Vec::new(), Vec::new());
    let ranked = rank(radius, |q, r| {
        let at = (centre.0 + q, centre.1 + r);
        let tile = (world.cell_of(at.0, at.1) == Some(cell)).then(|| world.known(at.0, at.1)).flatten()?;
        if !tile.cover.is_empty() {
            covered.push(((q, r), tile.cover));
        }
        let under = tile.under.into_iter().enumerate().map(|(nth, (floor, cover))| {
            if !cover.is_empty() {
                beneath.push(((q, r), nth as u8, cover));
            }
            floor
        });
        Some(Column { ground: tile.ground, water: tile.water.map(|water| water.surface), under: under.collect() })
    });
    let standing = on_surface(&ranked, centre, |surface| {
        let mut standing = Standing::default();
        standing.covered(centre, covered, surface);
        standing.beneath(centre, beneath, &ranked);
        standing.tiles.shrink_to_fit();
        standing.stand.shrink_to_fit();
        standing
    });
    (ranked, standing)
}

/// What `stand` makes with the surface of the island about `centre`, each
/// place on it measured from that centre: the tiles' own, sea where the
/// island has none.
fn on_surface<T>(ranked: &Ranked, centre: (i32, i32), stand: impl FnOnce(&mut LevelSurface) -> T) -> T {
    let height = |q: i32, r: i32| Some(ranked.ground_at(q - centre.0, r - centre.1).unwrap_or(Ground::level(world::island::SEA_FLOOR as i32)));
    let straight = |_: i32, _: i32| Bends::default();
    stand(&mut LevelSurface::new(0, Qrz { q: centre.0, r: centre.1, z: 0 }, &height, &straight))
}

impl Standing {
    /// Adds what each of `covers` stands on its tile, given by its place
    /// from `centre`, as the tiles stand it (`cover::place_cover`), so its
    /// card stands where its model does.
    fn covered(&mut self, centre: (i32, i32), covers: impl IntoIterator<Item = ((i32, i32), Cover)>, surface: &mut LevelSurface) {
        for ((q, r), cover) in covers {
            let at = (centre.0 + q, centre.1 + r);
            cover::standing_on(cover, at, centre, |stood| {
                let (y, _) = surface.on(at, stood.at).expect("every tile about it is read, or sea");
                self.tiles.push(((q, r), Foothold::Open));
                self.stand.push(stood.upright(y));
            });
        }
    }

    /// Adds what each of `covers` stands on the so-manieth tile under the
    /// ground of its column, or hangs from the rock over that, as the tiles
    /// have it. The sky is shut out of it whole, as it is of the floors there
    /// (`common_bevy::relief::Surface::shut`).
    fn beneath(&mut self, centre: (i32, i32), covers: impl IntoIterator<Item = ((i32, i32), u8, Cover)>, ranked: &Ranked) {
        for (tile, nth, cover) in covers {
            cover::standing_on(cover, (centre.0 + tile.0, centre.1 + tile.1), centre, |stood| {
                let [y, roof] = [Foothold::Floor(nth), Foothold::Roof(nth)].map(|on| ranked.stands_at(tile, on, stood.at));
                self.tiles.push((tile, if stood.kind == Kind::Stalactite { Foothold::Roof(nth) } else { Foothold::Floor(nth) }));
                self.stand.push(stood.under_rock(y, roof, 1.0));
            });
        }
    }
}

/// What stands on the island about `centre`, on which the world grew
/// `grown`, with `places` on it: a hub's tiles as the server told them,
/// a den's pieces, and round them what the den leaves of the world's.
fn settled(grown: &Standing, places: &[(Qrz, Place)], world: &world::World, centre: (i32, i32), ranked: &Ranked, map: &Map) -> Standing {
    let mut covers: HashMap<(i32, i32), Cover> = HashMap::new();
    for (at, place) in places {
        let from = (at.q - centre.0, at.r - centre.1);
        match place {
            Place::Hub { stands, .. } => covers.extend(stands.iter().map(|&(q, r, cover)| ((from.0 + q as i32, from.1 + r as i32), cover))),
            Place::Den(look) => covers.extend(cleared_ground(*at, look).map(|(tile, ring)| {
                let grew = world.known(tile.q, tile.r).map_or(Cover::NONE, |tile| tile.cover);
                ((tile.q - centre.0, tile.r - centre.1), cleared_cover(grew, (tile.q, tile.r), ring, look.clearing() + OPEN))
            })),
            // It stands by itself, near and far alike
            Place::Bridge(_) => {}
        }
    }
    let mut standing = Standing::default();
    // What lies under the ground there is as it was.
    for (&tile, &stood) in grown.tiles.iter().zip(&grown.stand).filter(|((tile, on), _)| *on != Foothold::Open || !covers.contains_key(tile)) {
        standing.tiles.push(tile);
        standing.stand.push(stood);
    }
    on_surface(ranked, centre, |surface| {
        standing.covered(centre, covers, surface);
        for (at, place) in places {
            let Place::Den(look) = place else { continue };
            for ((q, r), piece) in cover::den_pieces(*at, *look, Qrz { q: centre.0, r: centre.1, z: 0 }, map, |_, stands| surface.at(stands)) {
                standing.tiles.push(((q - centre.0, r - centre.1), Foothold::Open));
                standing.stand.push(piece);
            }
        }
    });
    standing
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
    (kit, places): (Res<CoverKit>, Res<Places>),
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
        if let Some(shown) = reliefs.islands.remove(&cell) {
            shown.take_down(&mut commands);
        }
    }

    // Each island not yet read is read and ranked, the nearest first.
    let pool = AsyncComputeTaskPool::get();
    for (&cell, &(_, centre, _)) in &wanted {
        reliefs.islands.entry(cell).or_insert(Shown { centre, ranked: None, standing: Arc::default(), ranking: None, meshing: None, landing: None, eye: None, entity: None });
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
            let (ranked, standing) = read(&world, cell, centre, radius);
            (Arc::new(ranked), Arc::new(standing))
        }));
    }

    // The nearest first, so what a frame has room for goes to the island the
    // tiles' edge crosses before any other.
    let mut room = PIECE;
    let mut islands: Vec<(CellId, &mut Shown)> = reliefs.islands.iter_mut().map(|(&cell, shown)| (cell, shown)).collect();
    islands.sort_by(|a, b| wanted[&a.0].0.total_cmp(&wanted[&b.0].0));
    for (cell, shown) in islands {
        if let Some((ranked, standing)) = shown.ranking.as_mut().and_then(|task| block_on(future::poll_once(task))) {
            (shown.ranked, shown.standing, shown.ranking) = (Some(ranked), standing, None);
        }
        if let Some(pieces) = shown.meshing.as_mut().and_then(|task| block_on(future::poll_once(task))) {
            let at = origin.render_tile(&map, Qrz { q: shown.centre.0, r: shown.centre.1, z: 0 });
            let entity = commands.spawn((ReliefMesh, Transform::from_translation(at), Visibility::Hidden)).id();
            (shown.meshing, shown.landing) = (None, Some(Landing { entity, pieces }));
        }
        // Shown the frame after the last piece went up: what stands on it is
        // taken into its stands in a frame of its own (`cover::draw`).
        if let Some(landing) = shown.landing.take_if(|landing| landing.pieces.is_empty()) {
            commands.entity(landing.entity).insert(Visibility::default());
            if let Some(before) = shown.entity.replace(landing.entity) {
                commands.entity(before).despawn();
            }
        }
        if let Some(Landing { entity, pieces }) = &mut shown.landing {
            while room > 0 {
                let Some((size, piece)) = pieces.pop() else { break };
                room = room.saturating_sub(size);
                // The land's shadows are drawn from its heights
                // (`plugins::horizon`), never from a shadow map. Its rivers
                // and lakes are solid, as the tiles' water is at their edge.
                match piece {
                    Piece::Ground(mesh) => commands.entity(*entity).with_child((Mesh3d(meshes.add(mesh)), MeshMaterial3d(terrain_material.for_level(LEVEL, &mut materials)), NotShadowCaster)),
                    Piece::Water(mesh) => commands.entity(*entity).with_child((Mesh3d(meshes.add(mesh)), MeshMaterial3d(water_material.1.clone()), NotShadowCaster)),
                    Piece::Cover(cover) => commands.entity(*entity).with_child((cover, Transform::default(), Visibility::default())),
                };
            }
        }
        // Drawn again once the edge has moved out of the strip it was
        // drawn for, and for an island past the strip, a share of the way
        // to it besides.
        let eye = from(shown.centre);
        let off = (wanted[&cell].0 - STRIP_WU.1).max(0.0);
        let moved = shown.eye.is_none_or(|was| was.distance(eye) > STEP_WU + MOVED * off);
        if let (Some(ranked), None, None, true) = (&shown.ranked, &shown.meshing, &shown.landing, moved) {
            let Some(biome) = solved.0.biome(cell) else { continue };
            let (ranked, grown, kit, world, centre) = (ranked.clone(), shown.standing.clone(), kit.kit.clone(), solved.0.clone(), shown.centre);
            let (places, map): (Vec<_>, _) = (places.0.iter().filter(|(at, _)| world.cell_of(at.q, at.r) == Some(cell)).map(|(at, place)| (*at, place.clone())).collect(), map.clone());
            shown.eye = Some(eye);
            shown.meshing = Some(pool.spawn(async move {
                let bends = |q: i32, r: i32| world.bends(centre.0 + q, centre.1 + r);
                let standing = if places.is_empty() { grown } else { Arc::new(settled(&grown, &places, &world, centre, &ranked, &map)) };
                let relief = ranked.mesh(eye, SLOPE, STRIP_WU, &bends, &standing.tiles);
                // Each goes with the ground under it, where that is
                // drawn off its own height.
                let raised = standing.stand.iter().zip(&relief.raised).map(|(&stood, raised)| CoverInstance { translation: stood.translation + Vec3::Y * *raised, biome, ..stood });
                let placed = standing.tiles.iter().map(|&(tile, _)| tile).zip(raised);
                let cover = cover::far_cover(placed, &kit, cell, |at| tolerance(eye, SLOPE, STRIP_WU.1, at));
                let ground = cut(&relief.ground, PIECE).into_iter().map(|piece| (piece.indices.len() / 3, Piece::Ground(ground_mesh(&piece, biome))));
                let water = (!relief.water.positions.is_empty()).then(|| ((relief.water.indices.len() + relief.water.faces.len()) / 3, Piece::Water(water_mesh(&relief.water))));
                let cover = cover.into_iter().flat_map(|cover| cover.cut(PIECE)).map(|piece| (piece.parts.iter().map(|part| part.instances.len()).sum(), Piece::Cover(piece)));
                ground.chain(water).chain(cover).collect()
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

/// `surface` in pieces of `most` triangles at the most, each of triangles
/// that lie together, in the order they had, with the vertices it takes.
fn cut(surface: &Surface, most: usize) -> Vec<Surface> {
    let corners: Vec<&[u32]> = surface.indices.chunks_exact(3).chain(surface.faces.chunks_exact(3)).collect();
    let place = |triangle: u32, axis: usize| surface.positions[corners[triangle as usize][0] as usize][axis];
    let mut triangles: Vec<u32> = (0..corners.len() as u32).collect();
    let (mut whole, mut small) = (vec![&mut triangles[..]], Vec::new());
    while let Some(piece) = whole.pop() {
        if piece.len() <= most {
            piece.sort_unstable();
            small.push(piece);
            continue;
        }
        let wide = |axis: usize| {
            let (lo, hi) = piece.iter().fold((f32::MAX, f32::MIN), |(lo, hi), &t| (lo.min(place(t, axis)), hi.max(place(t, axis))));
            hi - lo
        };
        let axis = if wide(0) > wide(2) { 0 } else { 2 };
        let middle = piece.len() / 2;
        piece.select_nth_unstable_by(middle, |&a, &b| place(a, axis).total_cmp(&place(b, axis)));
        let (one, other) = piece.split_at_mut(middle);
        whole.extend([one, other]);
    }
    let mut at = vec![u32::MAX; surface.positions.len()];
    small
        .into_iter()
        .filter(|piece| !piece.is_empty())
        .map(|piece| {
            let mut out = Surface::default();
            let own = || piece.iter().flat_map(|&t| corners[t as usize]).map(|&corner| corner as usize);
            for corner in own() {
                if at[corner] == u32::MAX {
                    at[corner] = out.positions.len() as u32;
                    out.positions.push(surface.positions[corner]);
                    out.normals.push(surface.normals[corner]);
                    out.falls.extend(surface.falls.get(corner));
                    out.shut.extend(surface.shut.get(corner));
                }
                out.indices.push(at[corner]);
            }
            for corner in own() {
                at[corner] = u32::MAX;
            }
            out
        })
        .collect()
}

/// The mesh the terrain's material draws of an island's ground, morphing
/// nowhere, with its `biome` and how far rock shuts the sky out of each vertex as
/// the tiles' mesh carries them (`common_bevy::summary_mesh::SummaryMeshResult::ground_uv`).
fn ground_mesh(ground: &Surface, biome: common::Biome) -> Mesh {
    let (positions, indices) = sunk(ground);
    let shut: Vec<[f32; 2]> = ground.shut.iter().map(|&shut| [biome as usize as f32, shut]).collect();
    crate::systems::world::build_bevy_mesh(&positions, &ground.normals, &shut, &indices, true)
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

    /// What an island stands is its tiles' own, every tree, bush, boulder
    /// and bouncer of them and all that stands under its ground, each on
    /// the tile it stands on, or under it, and no higher or lower than a walk
    /// from its middle.
    #[test]
    fn an_island_stands_all_its_tiles_do() {
        let world = world::World::new(world::WORLD_SEED);
        let haven = common_bevy::haven::launch();
        let cell = world.cell_of(haven.q, haven.r).expect("the haven stands on an island");
        let cloud = world.cloud(cell).expect("its cloud");
        let (centre, radius) = (cloud.centre, read_radius(&cloud));
        let (_, standing) = read(&world, cell, centre, radius);
        let (mut grown, mut lain, mut throwing, mut built, mut within) = (0, 0, 0, 0, 0);
        for q in -radius..=radius {
            for r in (-radius).max(-radius - q)..=radius.min(radius - q) {
                let (q, r) = (centre.0 + q, centre.1 + r);
                if world.cell_of(q, r) == Some(cell) {
                    let (cover, under) = (world.tile(q, r).cover, world.tile(q, r).under);
                    within += under.iter().filter(|(_, cover)| cover.bouncer().is_some()).count();
                    built += under.iter().flat_map(|(_, cover)| (0..common::TILE_SLOTS as usize).map(|k| cover.content(k))).filter(|content| *content != common::Content::Empty).count();
                    grown += cover.filled().count();
                    lain += cover.boulders().count();
                    throwing += cover.bouncer().is_some() as usize;
                }
            }
        }
        let of = |kinds: &[Kind]| standing.stand.iter().filter(|stood| kinds.contains(&stood.kind)).count();
        let (trees, bushes, boulders, bouncers) = (of(&[Kind::Pine, Kind::Deciduous]), of(&[Kind::Brush]), of(&[Kind::Boulder]), of(&[Kind::Bouncer]));
        assert!(trees > 0 && bushes > 0 && trees + bushes == grown, "{trees} trees and {bushes} bushes stand of {grown}");
        assert!(lain > 0 && boulders == lain, "{boulders} boulders lie of {lain}");
        assert!(throwing > 0 && bouncers == throwing + within, "{bouncers} bouncers stand of {throwing} and {within} in halls");
        assert!(built > 0);
        assert_eq!(standing.stand.len(), grown + lain + throwing + built);
        assert_eq!(standing.tiles.len(), standing.stand.len());
        for (&((q, r), on), stood) in standing.tiles.iter().zip(&standing.stand) {
            let (x, z) = flat_top_tile_center(q, r, 1.0);
            let tile = world.tile(centre.0 + q, centre.1 + r);
            let on = match on {
                Foothold::Open => tile.ground,
                Foothold::Floor(nth) => tile.under[nth as usize].0.ground,
                Foothold::Roof(nth) => tile.under[nth as usize].0.roof,
            };
            let ground = common_bevy::surface::height_y(on.above(0));
            assert!(stood.translation.xz().distance(Vec2::new(x, z)) < 1.0, "a {:?} of ({q}, {r}) off its tile", stood.kind);
            assert!((stood.translation.y - ground).abs() <= common::grid::RISE as f32, "a {:?} at ({q}, {r}) stands {} over its ground", stood.kind, stood.translation.y - ground);
        }
    }

    /// On a hub's ground stands what the server told of it, on a den's its
    /// pieces and what it left of the wood, and everywhere else what the
    /// world grew.
    #[test]
    fn an_island_stands_the_dens_and_hubs_on_it() {
        use common_bevy::{archetype::EnemyArchetype, den::DenLook};
        let world = world::World::new(world::WORLD_SEED);
        let haven = common_bevy::haven::launch();
        let cell = world.cell_of(haven.q, haven.r).expect("the haven stands on an island");
        let cloud = world.cloud(cell).expect("its cloud");
        let centre = cloud.centre;
        let (ranked, grown) = read(&world, cell, centre, read_radius(&cloud));
        let map = Map::new(qrz::Map::new(common::grid::HEX_RADIUS, common::grid::RISE as f32));
        // A den where a tree stands, and a hub far enough off to share none of its ground
        let tree = grown.stand.iter().position(|stood| stood.kind == Kind::Pine).or_else(|| grown.stand.iter().position(|stood| stood.kind == Kind::Deciduous)).expect("a tree");
        let ((tq, tr), _) = grown.tiles[tree];
        let den = Qrz { q: centre.0 + tq, r: centre.1 + tr, z: 0 };
        let look = DenLook { archetype: EnemyArchetype::ALL[0], seed: 0, yaw: 0.7, cleared: false };
        let (hub, _) = *grown.tiles.iter().find(|((q, _), on)| *on == Foothold::Open && (q - tq).abs() > 60).expect("a tree far from the den");
        let hearth = Qrz { q: centre.0 + hub.0, r: centre.1 + hub.1, z: 0 };
        let laid = common::building::Construct { kind: common::building::Kind::Hearth, of: common::gathering::Material::Limestone }.raised(Cover::NONE).unwrap();
        let places = [(den, Place::Den(look)), (hearth, Place::Hub { stands: vec![(0, 0, laid), (1, 0, Cover::NONE)], falls: Vec::new() })];
        let standing = settled(&grown, &places, &world, centre, &ranked, &map);

        assert_eq!(standing.tiles.len(), standing.stand.len());
        let on = |standing: &Standing, tile: (i32, i32)| standing.tiles.iter().zip(&standing.stand).filter(|((on, _), _)| *on == tile).map(|(_, stood)| stood.kind).collect::<Vec<_>>();
        assert_eq!(on(&standing, hub), [Kind::Hearth(common::gathering::Material::Limestone)]);
        assert!(on(&standing, (hub.0 + 1, hub.1)).is_empty());
        assert_eq!(standing.stand.iter().filter(|stood| matches!(stood.kind, Kind::Den(..))).count(), look.pieces().len());
        let trees = |standing: &Standing, tile| on(standing, tile).iter().filter(|kind| matches!(kind, Kind::Pine | Kind::Deciduous | Kind::Boulder)).count();
        for (tile, ring) in cleared_ground(den, &look).filter(|&(_, ring)| ring <= look.clearing() + OPEN) {
            assert_eq!(trees(&standing, (tile.q - centre.0, tile.r - centre.1)), 0, "the wood stands {ring} from the den");
        }
        let changed: std::collections::HashSet<(i32, i32)> = cleared_ground(den, &look).map(|(tile, _)| (tile.q - centre.0, tile.r - centre.1)).chain([hub, (hub.0 + 1, hub.1)]).collect();
        let elsewhere = |standing: &Standing| standing.tiles.iter().filter(|(tile, _)| !changed.contains(tile)).count();
        assert_eq!(elsewhere(&standing), elsewhere(&grown));
    }

    /// A cloud that comes takes no island out of the world, whether it is
    /// another's or the island's own, changed: that one is read again and
    /// stands as it was drawn meanwhile. Another world takes them all.
    #[test]
    fn an_island_drawn_stands_as_clouds_come() {
        use common_bevy::message::{Do, Event};
        let world = world::World::new(world::WORLD_SEED);
        let mut clouds = world.cells_about(0, 0, 2).into_iter().filter_map(|cell| world.cloud(cell));
        let (held, other) = (clouds.next().expect("an island"), clouds.next().expect("another"));
        let mut app = App::new();
        app.add_message::<Do>()
            .insert_resource(Map::new(qrz::Map::new(common::grid::HEX_RADIUS, common::grid::RISE as f32)))
            .init_resource::<Solved>()
            .init_resource::<Reliefs>()
            .add_systems(Update, crate::systems::far::take);
        let entered = || Event::Init { ent: Entity::PLACEHOLDER, dt: default(), calendar: default(), haven: Qrz { q: 0, r: 0, z: 0 }, seed: world::WORLD_SEED };
        let cloud = |cloud: &Cloud| Event::Cloud { ent: Entity::PLACEHOLDER, cloud: cloud.clone() };
        let tell = |app: &mut App, event: Event| {
            app.world_mut().write_message(Do { event });
            app.update();
        };
        tell(&mut app, entered());
        tell(&mut app, cloud(&held));
        let drawn = app.world_mut().spawn(ReliefMesh).id();
        let shown = Shown {
            centre: held.centre,
            ranked: Some(Arc::new(rank(1, |_, _| None))),
            standing: Arc::default(),
            ranking: None,
            meshing: None,
            landing: None,
            eye: Some(Vec2::ZERO),
            entity: Some(drawn),
        };
        app.world_mut().resource_mut::<Reliefs>().islands.insert(held.cell, shown);
        // Whether the island stands drawn, and whether it is held as read.
        let stands = |app: &App| (app.world().get::<ReliefMesh>(drawn).is_some(), app.world().resource::<Reliefs>().islands.get(&held.cell).is_some_and(|shown| shown.ranked.is_some()));

        tell(&mut app, cloud(&other));
        assert_eq!(stands(&app), (true, true), "another island's cloud came");
        tell(&mut app, cloud(&held));
        assert_eq!(stands(&app), (true, true), "its own came again as it was");
        let mut changed = held.clone();
        changed.points[0].z += 30.0;
        tell(&mut app, cloud(&changed));
        assert_eq!(stands(&app), (true, false), "its own came changed");
        tell(&mut app, entered());
        assert_eq!(stands(&app), (false, false), "another world was entered");
    }

    /// A surface cut in pieces is the same triangles, each once, with the
    /// corners it had and all that is told of them, and no piece over the
    /// most.
    #[test]
    fn a_surface_in_pieces_is_the_same_surface() {
        const WIDE: u32 = 40;
        let mut surface = Surface::default();
        for (i, j) in (0..=WIDE).flat_map(|j| (0..=WIDE).map(move |i| (i, j))) {
            surface.positions.push([i as f32, (i * j % 7) as f32, j as f32 * 0.5]);
            surface.normals.push([i as f32, 1.0, j as f32]);
            surface.shut.push((i + j) as f32);
        }
        for (i, j) in (0..WIDE).flat_map(|j| (0..WIDE).map(move |i| (i, j))) {
            let at = j * (WIDE + 1) + i;
            surface.indices.extend([at, at + 1, at + WIDE + 1]);
            surface.faces.extend([at + 1, at + WIDE + 2, at + WIDE + 1]);
        }
        let told = |surface: &Surface| {
            let corner = |&k: &u32| (surface.positions[k as usize], surface.normals[k as usize], surface.shut[k as usize]);
            let mut told: Vec<String> = surface.indices.chunks(3).chain(surface.faces.chunks(3)).map(|t| format!("{:?}", t.iter().map(corner).collect::<Vec<_>>())).collect();
            told.sort();
            told
        };
        let pieces = cut(&surface, 500);
        assert!(pieces.len() > 1 && pieces.iter().all(|piece| (1..=500).contains(&(piece.indices.len() / 3))));
        let mut together: Vec<String> = pieces.iter().flat_map(told).collect();
        together.sort();
        assert_eq!(together, told(&surface));
        assert!(cut(&Surface::default(), 500).is_empty());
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
