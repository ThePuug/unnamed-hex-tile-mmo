//! The land's own shadows: the ground about the player, read off the
//! frame into how high it stands against the sky toward the sun at a few
//! moments of its day (`common::horizon`), and kept as one texture every
//! lit material binds (`shaders/horizon.wesl`). The ground casts into no
//! shadow map: those are for what stands on it, and every shadow the land
//! casts, a ledge's at the player's feet or a range's across a plain, is
//! drawn from here and moves with the sun.
//!
//! The ground is the tiles and the three summary levels above them, each
//! from what the client holds of it and, where it holds none of a summary
//! level, from the finer levels and the map's tiles at the same centres. Rendering only
//! (INV-001): nothing here is read by physics.

use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::extract_resource::{ExtractResource, ExtractResourcePlugin},
    render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension},
    tasks::{block_on, futures_lite::future, AsyncComputeTaskPool, Task},
};
use common::{
    grid::RISE,
    horizon::{bearings, horizons, Level, LEVELS, SIDE, WAYS},
};
use common_bevy::{components::Loc, resources::map::Map, summary::LOD_LEVELS, summary_mesh::MeshRegionKey};

use std::sync::Arc;

use crate::{
    components::Viewed,
    resources::{ClientTimers, RenderOrigin, SummaryCache},
};

/// How soon after more ground has arrived it is read again, in seconds,
/// and how often it is read again whatever has arrived, which is how late
/// a summary the server revised is in the shadows. Reading the ground is
/// the lesser part: a level is looked over only where the reading finds
/// its ground, or a coarser level's, changed ([`due`]).
const EVERY: f32 = 4.0;
const AT_LEAST_EVERY: f32 = 60.0;
/// How far the player strays from the tile a level is centred on before
/// it is read about them again, in the level's cells.
const STRAY: i32 = 16;
/// How far the sun's path leans from the one the horizons were read for
/// before they are read again, as a tangent.
const LEANS: f32 = 0.004;

/// A texel's floats: the tangent toward each of the sun's moments, or a
/// level's placing; and a layer's bytes.
const PARTS: usize = WAYS;
const LAYER: usize = SIDE * SIDE * PARTS * 4;

/// The texture the shaders read: a layer to each level, and one more for
/// where each level lies. Bound by every lit material, and the same
/// texture from the first frame on, so a reading only changes its texels.
#[derive(Resource, Clone, ExtractResource)]
#[extract_app(bevy::render::RenderApp)]
pub struct HorizonCells(pub Handle<Image>);

impl FromWorld for HorizonCells {
    /// Nothing stands against the sky until the first reading lands.
    fn from_world(world: &mut World) -> Self {
        let size = Extent3d { width: SIDE as u32, height: SIDE as u32, depth_or_array_layers: LEVELS as u32 + 1 };
        let mut image = Image::new_fill(size, TextureDimension::D2, &[0; 4 * PARTS], TextureFormat::Rgba32Float, RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD);
        image.texture_view_descriptor = Some(TextureViewDescriptor { dimension: Some(TextureViewDimension::D2Array), ..default() });
        Self(world.resource_mut::<Assets<Image>>().add(image))
    }
}

/// What one reading found: each level's centre, the ground read, and a
/// level's layer of bytes where it was due.
struct Read {
    centres: [(i32, i32); LEVELS],
    lean: f32,
    ground: Arc<[Level; LEVELS]>,
    texels: [Vec<u8>; LEVELS],
}

/// Which levels are looked over again, the ground having been `before`
/// and being `now`: a level whose own ground changed, in its heights or
/// in where its square lies, and every finer level, since a look goes on
/// from its own level through the coarser ones; all of them where none
/// was read before or `all` says so.
fn due(before: Option<&[Level; LEVELS]>, now: &[Level; LEVELS], all: bool) -> [bool; LEVELS] {
    let Some(before) = before.filter(|_| !all) else { return [true; LEVELS] };
    // Unknown ground is NaN, which is not itself: bits are compared.
    let same = |a: &Level, b: &Level| a.origin == b.origin && a.heights.iter().zip(&b.heights).all(|(a, b)| a.to_bits() == b.to_bits());
    let mut due = [false; LEVELS];
    let mut coarser = false;
    for k in (0..LEVELS).rev() {
        coarser |= !same(&before[k], &now[k]);
        due[k] = coarser;
    }
    due
}

#[derive(Resource, Default)]
struct Horizon {
    /// The tile each level is centred on, the lean they were read for
    /// and the ground read, once a reading has landed.
    held: Option<([(i32, i32); LEVELS], f32, Arc<[Level; LEVELS]>)>,
    /// The bytes the texture holds, levels then placing.
    texels: Vec<u8>,
    reading: Option<Task<Read>>,
    read: f32,
    /// How many tiles and summary regions were held as the whole was
    /// last read.
    counted: (usize, usize),
}

/// How far the sun's whole path leans toward the south, as a tangent: its
/// rising and setting bearings are east and west turned by it.
#[derive(Resource, Default, Clone, Copy)]
pub struct SunLean(pub f32);

pub struct HorizonPlugin;

impl Plugin for HorizonPlugin {
    fn build(&self, app: &mut App) {
        // A material built before this plugin has made the texture already.
        app.init_resource::<HorizonCells>()
            .insert_resource(Horizon { texels: vec![0; LAYER * (LEVELS + 1)], ..default() })
            .init_resource::<SunLean>()
            .add_plugins(ExtractResourcePlugin::<HorizonCells>::default())
            .add_systems(Update, read);
    }
}

/// A level's height at each of its cells, in world units: the tile's
/// ground, or the summary the client holds there, else what it holds at
/// the same centre of a finer level or of the map's tiles; unknown where
/// it holds none. Ground under the sea stands at the sea.
fn ground(map: &Map, summaries: &SummaryCache, centres: [(i32, i32); LEVELS]) -> [Level; LEVELS] {
    let regions = common_bevy::summary::mesh_region_lattice();
    let mut seen: std::collections::HashMap<MeshRegionKey, Option<std::sync::Arc<crate::resources::RegionData>>> = default();
    let mut summary = |r: u32, sq: i32, sr: i32| -> Option<f64> {
        let (mn, mm) = regions.cell_id(sq, sr);
        let key = MeshRegionKey { r, mn, mm };
        let region = seen.entry(key).or_insert_with(|| summaries.get_region(&key)).as_ref()?;
        region.cells.get(&(sq, sr)).map(|cell| cell.ground().height())
    };
    std::array::from_fn(|k| {
        let scale = common::summary::scale(LOD_LEVELS[k]);
        let mut level = Level::about(scale, centres[k]);
        for j in 0..SIDE {
            for i in 0..SIDE {
                let (q, r) = level.tile(i, j);
                // The level's own cell, then each finer level's at the
                // same centre, which the levels' nesting makes one of its.
                let height = LOD_LEVELS[1..=k]
                    .iter()
                    .rev()
                    .find_map(|&finer| {
                        let width = common::summary::scale(finer);
                        summary(finer, q / width, r / width)
                    })
                    .or_else(|| map.ground_at(q, r).map(|ground| ground.height()));
                if let Some(height) = height {
                    level.heights[j * SIDE + i] = height.max(0.0) as f32 * RISE;
                }
            }
        }
        level
    })
}

/// Where each level lies from the render origin's tile, as the shader
/// reads it from the placing layer: the tiles from that tile back to the
/// level's first cell, the tiles to a cell, and that the level is read.
fn placing(origin: IVec2, origins: &[(i32, i32); LEVELS]) -> [[f32; PARTS]; LEVELS] {
    std::array::from_fn(|k| {
        let scale = common::summary::scale(LOD_LEVELS[k]);
        [(origin.x - origins[k].0 * scale) as f32, (origin.y - origins[k].1 * scale) as f32, scale as f32, 1.0]
    })
}

/// Reads the horizons about the player, off the frame, every while and as
/// the player strays or the sun's path leans, and keeps the texture's
/// placing on the render origin as it moves.
#[allow(clippy::too_many_arguments)]
fn read(
    mut horizon: ResMut<Horizon>,
    cells: Res<HorizonCells>,
    lean: Res<SunLean>,
    map: Res<Map>,
    summaries: Res<SummaryCache>,
    origin: Res<RenderOrigin>,
    player: Query<&Loc, With<Viewed>>,
    time: Res<Time<Real>>,
    mut images: ResMut<Assets<Image>>,
    timers: Res<ClientTimers>,
) {
    let _t = timers.scope("horizon");
    let mut changed = false;
    let landed = horizon.reading.as_mut().and_then(|task| block_on(future::poll_once(task)));
    if let Some(found) = landed {
        horizon.reading = None;
        for (k, texels) in found.texels.iter().enumerate() {
            let held = &mut horizon.texels[LAYER * k..LAYER * (k + 1)];
            if !texels.is_empty() && held != &texels[..] {
                held.copy_from_slice(texels);
                changed = true;
            }
        }
        horizon.held = Some((found.centres, found.lean, found.ground));
    }

    // The placing follows the render origin and the levels' centre.
    if let Some((_, _, ground)) = &horizon.held {
        let placed = placing(IVec2::new(origin.tile().q, origin.tile().r), &std::array::from_fn(|k| ground[k].origin));
        let flat: Vec<u8> = placed.iter().flatten().flat_map(|part| part.to_le_bytes()).collect();
        if horizon.texels[LAYER * LEVELS..LAYER * LEVELS + flat.len()] != flat[..] {
            horizon.texels[LAYER * LEVELS..LAYER * LEVELS + flat.len()].copy_from_slice(&flat);
            changed = true;
        }
    }
    if changed {
        if let Some(mut image) = images.get_mut(&cells.0) {
            match image.data.as_mut() {
                Some(data) => data.copy_from_slice(&horizon.texels),
                None => image.data = Some(horizon.texels.clone()),
            }
        }
    }

    if horizon.reading.is_some() {
        return;
    }
    let Ok(loc) = player.single() else { return };
    let now = time.elapsed_secs();
    // A level that has not strayed keeps its centre, so its texels keep
    // their places; one that has is read about the player.
    let strayed: [bool; LEVELS] = std::array::from_fn(|k| {
        horizon.held.as_ref().is_none_or(|(centres, _, _)| {
            let (dq, dr) = (loc.q - centres[k].0, loc.r - centres[k].1);
            dq.abs().max(dr.abs()).max((dq + dr).abs()) > STRAY * common::summary::scale(LOD_LEVELS[k])
        })
    });
    let leaned = horizon.held.as_ref().is_some_and(|(_, held, _)| (held - lean.0).abs() > LEANS);
    // Counted only once a reading could follow: the count walks the map.
    let since = now - horizon.read;
    let counted = if since >= EVERY { (map.len(), summaries.len()) } else { horizon.counted };
    let again = leaned || since >= AT_LEAST_EVERY || counted != horizon.counted;
    if !again && !strayed.contains(&true) {
        return;
    }
    if again {
        horizon.read = now;
        horizon.counted = counted;
    }
    let centres: [(i32, i32); LEVELS] = std::array::from_fn(|k| match &horizon.held {
        Some((centres, _, _)) if !strayed[k] => centres[k],
        _ => (loc.q, loc.r),
    });
    let before = horizon.held.as_ref().map(|(_, _, ground)| ground.clone());
    let (map, summaries, lean, timers) = (map.clone(), summaries.clone(), lean.0, timers.clone());
    horizon.reading = Some(AsyncComputeTaskPool::get().spawn(async move {
        let ground = {
            let _t = timers.scope("horizon_ground");
            Arc::new(ground(&map, &summaries, centres))
        };
        let _t = timers.scope("horizon_looks");
        let found = horizons(&ground, bearings(lean), crate::systems::world::CAST_ABOVE.tan(), due(before.as_deref(), &ground, leaned));
        let texels = found.map(|level| level.into_iter().flatten().flat_map(|stands| stands.to_le_bytes()).collect());
        Read { centres, lean, ground, texels }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ground changed at a level is looked over there and at every finer
    /// level, and at no coarser one; ground as it was, at none; a level
    /// whose square moved, as one whose heights did; and with no ground
    /// read before, or told to, all of them.
    #[test]
    fn a_level_is_due_where_it_or_a_coarser_one_changed() {
        let land = |centre| -> [Level; LEVELS] { std::array::from_fn(|k| Level::about(common::summary::scale(LOD_LEVELS[k]), centre)) };
        let before = land((0, 0));
        assert_eq!(due(Some(&before), &land((0, 0)), false), [false; LEVELS]);
        assert_eq!(due(None, &before, false), [true; LEVELS]);
        assert_eq!(due(Some(&before), &before.clone(), true), [true; LEVELS]);
        for changed in 0..LEVELS {
            let mut now = before.clone();
            now[changed].heights[7] = 3.0;
            assert_eq!(due(Some(&before), &now, false), std::array::from_fn(|k| k <= changed), "level {changed}");
        }
        // Ten tiles on, the finer squares have moved, and the widest
        // level's cell still holds the tile.
        let moved = due(Some(&before), &land((10, 0)), false);
        assert!(moved[0] && moved[1] && !moved[LEVELS - 1]);
    }

    /// A cell's texel is found from a rendered point by the placing as
    /// the shader finds it: the point's tiles from the render origin's
    /// tile, plus the placing's offset, over its scale, is the cell.
    #[test]
    fn the_placing_finds_a_cell_from_the_render_origin() {
        let centre = (107_289, -7_677);
        let levels: [Level; LEVELS] = std::array::from_fn(|k| Level::about(common::summary::scale(LOD_LEVELS[k]), centre));
        let origin = IVec2::new(centre.0 + 40, centre.1 - 13);
        let placed = placing(origin, &std::array::from_fn(|k| levels[k].origin));
        for (level, placed) in levels.iter().zip(placed) {
            let (i, j) = (100, 37);
            let (q, r) = level.tile(i, j);
            let from_origin = Vec2::new((q - origin.x) as f32, (r - origin.y) as f32);
            let at = (from_origin + Vec2::new(placed[0], placed[1])) / placed[2];
            assert_eq!((at.x, at.y), (i as f32, j as f32));
        }
    }
}
