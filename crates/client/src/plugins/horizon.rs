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
    render::{
        extract_resource::{ExtractResource, ExtractResourcePlugin},
        render_asset::RenderAssets,
        render_resource::{Extent3d, Origin3d, TexelCopyBufferLayout, TexelCopyTextureInfo, TextureAspect, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension},
        renderer::RenderQueue,
        texture::GpuImage,
        ExtractSchedule, MainWorld, Render, RenderApp, RenderSystems,
    },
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
/// texels: what changed of them is written over on the GPU ([`Written`]),
/// and no copy of the rest is kept.
#[derive(Resource, Clone, ExtractResource)]
#[extract_app(bevy::render::RenderApp)]
pub struct HorizonCells(pub Handle<Image>);

impl FromWorld for HorizonCells {
    /// Nothing stands against the sky until the first reading lands.
    fn from_world(world: &mut World) -> Self {
        let size = Extent3d { width: SIDE as u32, height: SIDE as u32, depth_or_array_layers: LEVELS as u32 + 2 };
        let mut image = Image::new_fill(size, TextureDimension::D2, &[0; 4 * PARTS], TextureFormat::Rgba32Float, RenderAssetUsages::RENDER_WORLD);
        image.texture_view_descriptor = Some(TextureViewDescriptor { dimension: Some(TextureViewDimension::D2Array), ..default() });
        Self(world.resource_mut::<Assets<Image>>().add(image))
    }
}

/// A layer's texels, or the first of them, row by row.
type Texels = Arc<Vec<[f32; PARTS]>>;

/// What a reading found, and the texture holds: the tile each level is
/// centred on, the lean they were read for, the ground read, the horizon of
/// each of its cells as `common::horizon` finds them, and the tiles' heights
/// and roofs. No horizon is found while the land casts no shade.
#[derive(Clone)]
struct Held {
    centres: [(i32, i32); LEVELS],
    lean: f32,
    ground: Arc<[Level; LEVELS]>,
    found: [Texels; LEVELS],
    heights: Texels,
}

/// One reading: what it found, the layers it found otherwise than the
/// reading before, and how many levels it looked over.
struct Read {
    held: Held,
    changed: Vec<usize>,
    looked: u32,
}

/// What is to be written over what the texture holds, each to the layer it
/// names from that layer's first texel on. It is tens of megabytes, and a
/// change to its `Image` would copy and send the whole.
#[derive(Resource, Default)]
struct Written(Vec<(usize, Texels)>);

#[derive(Resource, Default)]
struct Horizon {
    /// The last reading to land.
    held: Option<Held>,
    /// The placing the texture holds ([`placing`]).
    placed: [[f32; PARTS]; LEVELS + 2],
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
            .init_resource::<Horizon>()
            .init_resource::<Written>()
            .init_resource::<SunLean>()
            .add_plugins(ExtractResourcePlugin::<HorizonCells>::default())
            .add_systems(Update, read);
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else { return };
        render_app
            .init_resource::<Written>()
            .add_systems(ExtractSchedule, extract_written)
            .add_systems(Render, write.in_set(RenderSystems::PrepareResources));
    }
}

/// Takes what the main world has written, behind whatever still waits for
/// the texture to be made.
fn extract_written(mut main: ResMut<MainWorld>, mut written: ResMut<Written>) {
    written.0.append(&mut main.resource_mut::<Written>().0);
}

fn write(mut written: ResMut<Written>, cells: Res<HorizonCells>, images: Res<RenderAssets<GpuImage>>, queue: Res<RenderQueue>) {
    let Some(image) = images.get(&cells.0) else { return };
    for (layer, texels) in written.0.drain(..) {
        let width = texels.len().min(SIDE);
        queue.write_texture(
            TexelCopyTextureInfo { texture: &image.texture, mip_level: 0, origin: Origin3d { x: 0, y: 0, z: layer as u32 }, aspect: TextureAspect::All },
            bytemuck::cast_slice(&texels),
            TexelCopyBufferLayout { offset: 0, bytes_per_row: Some((width * PARTS * 4) as u32), rows_per_image: None },
            Extent3d { width: width as u32, height: (texels.len() / width) as u32, depth_or_array_layers: 1 },
        );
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
fn heights(tiles: &Level, map: &Map, far: &FarGround) -> Vec<[f32; PARTS]> {
    let texel = |c: usize| {
        let (q, r) = tiles.tile(c % SIDE, c / SIDE);
        let roof = match map.ground_at(q, r) {
            Some(_) => map.highest_roof(q, r).map(|roof| roof.height()),
            None => far.highest_roof(q, r),
        };
        let stands = Some(tiles.heights[c]).filter(|height| !height.is_nan());
        [stands.unwrap_or(f32::MIN), roof.map_or(f32::MIN, |roof| roof as f32 * RISE), 0.0, 0.0]
    };
    (0..SIDE * SIDE).map(texel).collect()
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
    mut written: ResMut<Written>,
    lean: Res<SunLean>,
    map: Res<Map>,
    (reliefs, solved): (Res<crate::systems::relief::Reliefs>, Res<crate::systems::far::Solved>),
    origin: Res<RenderOrigin>,
    player: Query<&Loc, With<Viewed>>,
    (time, clock, server): (Res<Time<Real>>, Res<Time>, Res<Server>),
    metrics: Res<Metrics>,
    video: Res<VideoSettings>,
) {
    let _t = metrics.time(&m::HORIZON);
    let shaded = video.shadows.of_land();
    let landed = horizon.reading.as_mut().and_then(|task| block_on(future::poll_once(task)));
    if let Some(Read { held, changed, looked }) = landed {
        horizon.reading = None;
        metrics.record(&m::HORIZON_UPLOADS, changed.len() as u32);
        metrics.record(&m::HORIZON_LEVELS, looked);
        written.0.extend(changed.into_iter().map(|layer| (layer, held.found.get(layer).unwrap_or(&held.heights).clone())));
        horizon.held = Some(held);
        horizon.landed = time.elapsed();
    }
    metrics.record(&m::HORIZON_AGE, if horizon.held.is_some() { (time.elapsed() - horizon.landed).as_secs_f32() } else { 0.0 });
    metrics.record(&m::HORIZON_READING, u8::from(horizon.reading.is_some()));
    metrics.record(&m::HORIZON_TEXTURE, TEXTURE_BYTES as f64 / 1_048_576.0);

    // By a quarter of a level, or the placing would be written every frame.
    let snow = (weather::snow_line(server.wall(server.now(clock.elapsed().as_millis())), None) * 4.0).round() / 4.0;
    // The placing follows the render origin and the levels' centre.
    if let Some(Held { ground, found, .. }) = &horizon.held {
        // No level is there to read while the shade is off, nor until it has
        // been looked over once it is on.
        let looked = shaded && !found[0].is_empty();
        let placed = placing(IVec2::new(origin.tile().q, origin.tile().r), &std::array::from_fn(|k| ground[k].origin), looked, snow);
        if horizon.placed != placed {
            written.0.push((LEVELS, Arc::new(placed.to_vec())));
            horizon.placed = placed;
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
        horizon.held.as_ref().is_none_or(|Held { centres, .. }| {
            let (dq, dr) = (loc.q - centres[k].0, loc.r - centres[k].1);
            dq.abs().max(dr.abs()).max((dq + dr).abs()) > STRAY * common::summary::scale(LOD_LEVELS[k])
        })
    });
    let leaned = horizon.held.as_ref().is_some_and(|held| (held.lean - lean.0).abs() > LEANS);
    let unlooked = shaded && horizon.held.as_ref().is_some_and(|held| held.found[0].is_empty());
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
        Some(Held { centres, .. }) if !strayed[k] => centres[k],
        _ => (loc.q, loc.r),
    });
    let before = horizon.held.clone();
    let (map, lean, timers) = (map.clone(), lean.0, metrics.clone());
    horizon.reading = Some(AsyncComputeTaskPool::get().spawn(async move {
        let (ground, heights) = {
            let _t = timers.time(&common::metrics::client::HORIZON_GROUND);
            let ground = ground(&map, &far, centres);
            let heights = heights(&ground[0], &map, &far);
            (Arc::new(ground), Arc::new(heights))
        };
        let rose = before.as_ref().is_none_or(|before| !same(&before.heights, &heights));
        let mut changed = if rose { vec![LEVELS + 1] } else { Vec::new() };
        if !shaded {
            return Read { held: Held { centres, lean, ground, found: default(), heights }, changed, looked: 0 };
        }
        let _t = timers.time(&common::metrics::client::HORIZON_LOOKS);
        let (ways, least) = (bearings(lean), crate::systems::world::CAST_ABOVE.tan());
        // What was found is kept wherever the ground it was found of is
        // not due, each cell at its place in a square that moved.
        let (due, mut found) = match before.as_ref().filter(|_| !leaned && !unlooked) {
            Some(was) => (due(&was.ground, &ground, ways, least), placed(was.found.each_ref().map(|found| &found[..]), &was.ground, &ground)),
            // A sun on another path is behind other ground: nothing found is kept.
            None => (all_due(), default()),
        };
        horizons(&ground, ways, least, &due, &mut found);
        let found = found.map(Arc::new);
        changed.extend((0..LEVELS).filter(|&k| before.as_ref().is_none_or(|before| !same(&before.found[k], &found[k]))));
        let looked = due.iter().filter(|level| level.contains(&true)).count() as u32;
        Read { held: Held { centres, lean, ground, found, heights }, changed, looked }
    }));
}

/// Whether two layers are alike to the bit.
fn same(one: &Texels, other: &Texels) -> bool {
    bytemuck::cast_slice::<_, u8>(one) == bytemuck::cast_slice::<_, u8>(other)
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
