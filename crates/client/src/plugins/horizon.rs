//! The land's own shadows: the ground about the player, read off the
//! frame into how high it stands against the sky toward the sun at a few
//! moments of its day (`common::horizon`), and kept as one texture every
//! lit material binds (`shaders/horizon.wesl`). The ground casts into no
//! shadow map: those are for what stands on it, and every shadow the land
//! casts, a ledge's at the player's feet or a range's across a plain, is
//! drawn from here and moves with the sun.
//!
//! Beside that it holds how high the tiles stand and where the rock over
//! what is hollow under them begins, so what moves is known to be under rock
//! by its place and its height: the ground's own vertices say that of
//! themselves, and what stands on the ground of itself.
//!
//! And it holds how high snow lies from now (`weather::snow_line`), so the ground,
//! near and far, and what grows on it are white from one line.
//!
//! The ground is read at the tiles and at three wider levels above them,
//! each a tile to a cell: the map's tile where the client holds it, else
//! the far ground's (`systems::relief`). Rendering only (INV-001):
//! nothing here is read by physics.

use bevy::{
    asset::RenderAssetUsages,
    prelude::*,
    render::extract_resource::{ExtractResource, ExtractResourcePlugin},
    render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension},
    tasks::{block_on, futures_lite::future, AsyncComputeTaskPool, Task},
};
use common::{
    metrics::client as m,
    grid::RISE,
    horizon::{all_due, bearings, due, horizons, placed, Level, LEVELS, SIDE, WAYS},
};
use common_bevy::{components::Loc, resources::map::Map, summary::LOD_LEVELS, weather};

use std::{sync::Arc, time::Duration};

use crate::{
    components::Viewed,
    plugins::settings::VideoSettings,
    resources::{Metrics, RenderOrigin, Server},
    systems::relief::FarGround,
};

/// How soon after more ground has arrived it is read again, and how often
/// it is read again whatever has arrived. Reading the ground is
/// the lesser part: the ground is looked over only where the reading
/// finds it due (`common::horizon::due`), the blocks that changed and
/// the blocks that read them.
const EVERY: Duration = Duration::from_secs(4);
const AT_LEAST_EVERY: Duration = Duration::from_secs(60);
/// How far the player strays from the tile a level is centred on before
/// it is read about them again, in the level's cells.
const STRAY: i32 = 16;
/// The tiles' square holds the tiles' band however the player has strayed
/// from its centre, and the cells at its rim that give way to the next
/// level out (`RIM` in `shaders/horizon.wesl`).
const _: () = assert!(SIDE as i32 / 2 >= (common_bevy::summary::TILES_REACH_WU / 1.5) as i32 + STRAY + 8);
/// How far the sun's path leans from the one the horizons were read for
/// before they are read again, as a tangent.
const LEANS: f32 = 0.004;

/// A texel's floats: the tangent toward each of the sun's moments, or a
/// level's placing; and a layer's bytes.
const PARTS: usize = WAYS;
const LAYER: usize = SIDE * SIDE * PARTS * 4;

/// The texture the shaders read: a layer to each level, one more for
/// where each level lies, and one for how high the tiles stand, so ground
/// takes its shade from tiles of its own height, and where the rock over
/// what is hollow under them begins. Bound by every lit material, and the
/// same texture from the first frame on, so a reading only changes its
/// texels.
#[derive(Resource, Clone, ExtractResource)]
#[extract_app(bevy::render::RenderApp)]
pub struct HorizonCells(pub Handle<Image>);

impl FromWorld for HorizonCells {
    /// Nothing stands against the sky until the first reading lands.
    fn from_world(world: &mut World) -> Self {
        let size = Extent3d { width: SIDE as u32, height: SIDE as u32, depth_or_array_layers: LEVELS as u32 + 2 };
        let mut image = Image::new_fill(size, TextureDimension::D2, &[0; 4 * PARTS], TextureFormat::Rgba32Float, RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD);
        image.texture_view_descriptor = Some(TextureViewDescriptor { dimension: Some(TextureViewDimension::D2Array), ..default() });
        Self(world.resource_mut::<Assets<Image>>().add(image))
    }
}

/// Every cell's horizon, a level at a time, as `common::horizon` finds
/// them.
type Found = [Vec<[f32; WAYS]>; LEVELS];

/// What one reading found: each level's centre, the ground read, every
/// horizon of it, a level's layer of bytes where any of it was due or
/// its square moved, and the tiles' heights and roofs as theirs. No
/// horizon is found while the land casts no shade.
struct Read {
    centres: [(i32, i32); LEVELS],
    lean: f32,
    ground: Arc<[Level; LEVELS]>,
    found: Arc<Found>,
    texels: [Vec<u8>; LEVELS],
    heights: Vec<u8>,
}

#[derive(Resource, Default)]
struct Horizon {
    /// The tile each level is centred on, the lean they were read for,
    /// the ground read and its horizons, once a reading has landed.
    held: Option<([(i32, i32); LEVELS], f32, Arc<[Level; LEVELS]>, Arc<Found>)>,
    /// The bytes the texture holds, levels then placing then heights.
    texels: Vec<u8>,
    reading: Option<Task<Read>>,
    /// When the ground was last read and when the last reading landed, both
    /// on the real clock.
    read: Duration,
    landed: Duration,
    /// How many tiles and far islands were held as the whole was last
    /// read.
    counted: (usize, usize),
}

/// The texture's size in bytes.
const TEXTURE_BYTES: usize = LAYER * (LEVELS + 2);

/// How far the sun's whole path leans toward the south, as a tangent: its
/// rising and setting bearings are east and west turned by it.
#[derive(Resource, Default, Clone, Copy)]
pub struct SunLean(pub f32);

pub struct HorizonPlugin;

impl Plugin for HorizonPlugin {
    fn build(&self, app: &mut App) {
        // A material built before this plugin has made the texture already.
        app.init_resource::<HorizonCells>()
            .insert_resource(Horizon { texels: vec![0; TEXTURE_BYTES], ..default() })
            .init_resource::<SunLean>()
            .add_plugins(ExtractResourcePlugin::<HorizonCells>::default())
            .add_systems(Update, read);
    }
}

/// A level's height at each of its cells, in world units: the map's tile
/// at the cell's centre, else the far ground's there; unknown where
/// neither holds it. Ground under the sea stands at the sea.
fn ground(map: &Map, far: &FarGround, centres: [(i32, i32); LEVELS]) -> [Level; LEVELS] {
    std::array::from_fn(|k| {
        let scale = common::summary::scale(LOD_LEVELS[k]);
        let mut level = Level::about(scale, centres[k]);
        for j in 0..SIDE {
            for i in 0..SIDE {
                let (q, r) = level.tile(i, j);
                if let Some(height) = map.ground_at(q, r).map(|ground| ground.height()).or_else(|| far.height(q, r)) {
                    level.heights[j * SIDE + i] = height.max(0.0) as f32 * RISE;
                }
            }
        }
        level
    })
}

/// The layer of the tiles' heights, a texel to a cell of the first level:
/// how high its open ground stands, and where the rock over the highest of
/// what is hollow under that begins, in world units. Ground not known is at
/// no height any other is, and rock begins nowhere over a tile with none.
fn heights(tiles: &Level, map: &Map, far: &FarGround) -> Vec<u8> {
    let texel = |c: usize| {
        let (q, r) = tiles.tile(c % SIDE, c / SIDE);
        let roof = match map.ground_at(q, r) {
            Some(_) => map.highest_roof(q, r).map(|roof| roof.height()),
            None => far.highest_roof(q, r),
        };
        let stands = Some(tiles.heights[c]).filter(|height| !height.is_nan());
        [stands.unwrap_or(f32::MIN), roof.map_or(f32::MIN, |roof| roof as f32 * RISE), 0.0, 0.0]
    };
    (0..SIDE * SIDE).flat_map(texel).flat_map(f32::to_le_bytes).collect()
}

/// Where each level lies from the render origin's tile, as the shader
/// reads it from the placing layer, and after them the tiles' heights: the
/// tiles from that tile back to its first cell, the tiles to a cell, and
/// that it is read, which no level is that is not `shaded`. Last, the level `snow`
/// lies from, and that it is known.
fn placing(origin: IVec2, origins: &[(i32, i32); LEVELS], shaded: bool, snow: f32) -> [[f32; PARTS]; LEVELS + 2] {
    std::array::from_fn(|k| {
        if k > LEVELS {
            return [snow, 0.0, 0.0, 1.0];
        }
        let (level, read) = if k < LEVELS { (k, shaded) } else { (0, true) };
        let scale = common::summary::scale(LOD_LEVELS[level]);
        [(origin.x - origins[level].0 * scale) as f32, (origin.y - origins[level].1 * scale) as f32, scale as f32, f32::from(u8::from(read))]
    })
}

/// Reads the horizons about the player, off the frame, every while and as
/// the player strays or the sun's path leans, and keeps the texture's
/// placing on the render origin as it moves. While the land casts no shade
/// its ground is read and no horizon: what is under rock is dim all the same.
#[allow(clippy::too_many_arguments)]
fn read(
    mut horizon: ResMut<Horizon>,
    cells: Res<HorizonCells>,
    lean: Res<SunLean>,
    map: Res<Map>,
    (reliefs, solved): (Res<crate::systems::relief::Reliefs>, Res<crate::systems::far::Solved>),
    origin: Res<RenderOrigin>,
    player: Query<&Loc, With<Viewed>>,
    (time, clock, server): (Res<Time<Real>>, Res<Time>, Res<Server>),
    mut images: ResMut<Assets<Image>>,
    metrics: Res<Metrics>,
    video: Res<VideoSettings>,
) {
    let _t = metrics.time(&m::HORIZON);
    let shaded = video.shadows.of_land();
    let mut changed = false;
    let landed = horizon.reading.as_mut().and_then(|task| block_on(future::poll_once(task)));
    if let Some(found) = landed {
        horizon.reading = None;
        let layers = found.texels.iter().enumerate().chain([(LEVELS + 1, &found.heights)]);
        for (k, texels) in layers {
            let held = &mut horizon.texels[LAYER * k..LAYER * (k + 1)];
            if !texels.is_empty() && held != &texels[..] {
                held.copy_from_slice(texels);
                changed = true;
            }
        }
        horizon.held = Some((found.centres, found.lean, found.ground, found.found));
        horizon.landed = time.elapsed();
        metrics.record(&m::HORIZON_LEVELS, found.texels.iter().filter(|texels| !texels.is_empty()).count() as u32);
    }
    metrics.record(&m::HORIZON_AGE, if horizon.held.is_some() { (time.elapsed() - horizon.landed).as_secs_f32() } else { 0.0 });
    metrics.record(&m::HORIZON_READING, u8::from(horizon.reading.is_some()));
    metrics.record(&m::HORIZON_TEXTURE, TEXTURE_BYTES as f64 / 1_048_576.0);

    // By a quarter of a level: the whole texture goes up as anything in it changes.
    let snow = (weather::snow_line(server.wall(server.now(clock.elapsed().as_millis())), None) * 4.0).round() / 4.0;
    // The placing follows the render origin and the levels' centre.
    if let Some((_, _, ground, found)) = &horizon.held {
        // No level is there to read while the shade is off, nor until it has
        // been looked over once it is on.
        let looked = shaded && !found[0].is_empty();
        let placed = placing(IVec2::new(origin.tile().q, origin.tile().r), &std::array::from_fn(|k| ground[k].origin), looked, snow);
        let flat: Vec<u8> = placed.iter().flatten().flat_map(|part| part.to_le_bytes()).collect();
        if horizon.texels[LAYER * LEVELS..LAYER * LEVELS + flat.len()] != flat[..] {
            horizon.texels[LAYER * LEVELS..LAYER * LEVELS + flat.len()].copy_from_slice(&flat);
            changed = true;
        }
    }
    if changed {
        metrics.record(&m::HORIZON_UPLOADS, 1);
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
    let now = time.elapsed();
    // A level that has not strayed keeps its centre, so its texels keep
    // their places; one that has is read about the player.
    let strayed: [bool; LEVELS] = std::array::from_fn(|k| {
        horizon.held.as_ref().is_none_or(|(centres, _, _, _)| {
            let (dq, dr) = (loc.q - centres[k].0, loc.r - centres[k].1);
            dq.abs().max(dr.abs()).max((dq + dr).abs()) > STRAY * common::summary::scale(LOD_LEVELS[k])
        })
    });
    let leaned = horizon.held.as_ref().is_some_and(|(_, held, _, _)| (held - lean.0).abs() > LEANS);
    let unlooked = shaded && horizon.held.as_ref().is_some_and(|(_, _, _, found)| found[0].is_empty());
    // Counted only once a reading could follow: the count walks the map.
    let since = now - horizon.read;
    let far = reliefs.ground(&solved);
    let counted = if since >= EVERY { (map.len(), far.len()) } else { horizon.counted };
    let again = leaned || unlooked || since >= AT_LEAST_EVERY || counted != horizon.counted;
    if !again && !strayed.contains(&true) {
        return;
    }
    if again {
        horizon.read = now;
        horizon.counted = counted;
    }
    let centres: [(i32, i32); LEVELS] = std::array::from_fn(|k| match &horizon.held {
        Some((centres, _, _, _)) if !strayed[k] => centres[k],
        _ => (loc.q, loc.r),
    });
    // A sun on another path is behind other ground: nothing found is kept.
    let before = horizon.held.as_ref().filter(|_| !leaned && !unlooked).map(|(_, _, ground, found)| (ground.clone(), found.clone()));
    let (map, lean, timers) = (map.clone(), lean.0, metrics.clone());
    horizon.reading = Some(AsyncComputeTaskPool::get().spawn(async move {
        let (ground, heights) = {
            let _t = timers.time(&common::metrics::client::HORIZON_GROUND);
            let ground = ground(&map, &far, centres);
            let heights = heights(&ground[0], &map, &far);
            (Arc::new(ground), heights)
        };
        if !shaded {
            return Read { centres, lean, ground, found: Arc::default(), texels: default(), heights };
        }
        let _t = timers.time(&common::metrics::client::HORIZON_LOOKS);
        let (ways, least) = (bearings(lean), crate::systems::world::CAST_ABOVE.tan());
        // What was found is kept wherever the ground it was found of is
        // not due, each cell at its place in a square that moved.
        let (due, mut found): (_, Found) = match &before {
            Some((was, found)) => (due(was, &ground, ways, least), placed(found, was, &ground)),
            None => (all_due(), default()),
        };
        horizons(&ground, ways, least, &due, &mut found);
        let texels = std::array::from_fn(|k| {
            let moved = before.as_ref().is_some_and(|(was, _)| was[k].origin != ground[k].origin);
            if !moved && !due[k].contains(&true) {
                return Vec::new();
            }
            found[k].iter().flatten().flat_map(|stands| stands.to_le_bytes()).collect()
        });
        Read { centres, lean, ground, found: Arc::new(found), texels, heights }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cell's texel is found from a rendered point by the placing as
    /// the shader finds it: the point's tiles from the render origin's
    /// tile, plus the placing's offset, over its scale, is the cell.
    #[test]
    fn the_placing_finds_a_cell_from_the_render_origin() {
        let centre = (107_289, -7_677);
        let levels: [Level; LEVELS] = std::array::from_fn(|k| Level::about(common::summary::scale(LOD_LEVELS[k]), centre));
        let origin = IVec2::new(centre.0 + 40, centre.1 - 13);
        let placed = placing(origin, &std::array::from_fn(|k| levels[k].origin), true, 0.0);
        for (level, placed) in levels.iter().chain([&levels[0]]).zip(placed) {
            let (i, j) = (100, 37);
            let (q, r) = level.tile(i, j);
            let from_origin = Vec2::new((q - origin.x) as f32, (r - origin.y) as f32);
            let at = (from_origin + Vec2::new(placed[0], placed[1])) / placed[2];
            assert_eq!((at.x, at.y), (i as f32, j as f32));
        }
    }
}
