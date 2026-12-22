//! The sea: a camera-following disc at sea level, and the material
//! every water surface is drawn with.
//!
//! The sea is a surface of constant height everywhere in the world, so it
//! needs no per-chunk geometry, no decimation, and no streaming: one disc
//! centred under the camera covers it past the horizon, in rings the
//! world's curve bends it at (`systems::curve`). Lakes and rivers
//! stand above it at a surface per tile, built with each mesh region by the
//! terrain pipeline and drawn with the material this plugin owns.

use std::{cmp::Reverse, collections::BinaryHeap, time::Duration};

use bevy::{
    asset::RenderAssetUsages,
    image::ImageSampler,
    mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology},
    pbr::{ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline},
    ecs::system::SystemParam,
    prelude::*,
    render::render_resource::{AsBindGroup, Extent3d, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension},
    shader::ShaderRef,
    tasks::{block_on, futures_lite::future, AsyncComputeTaskPool, Task},
};
use common_bevy::{
    components::{entity_type::{actor::ActorIdentity, EntityType}, position::{Position, VisualPosition}, status::Status, Loc},
    resources::map::Map,
    systems::movement::swimming,
};

use crate::{
    components::Viewed,
    resources::{LoadedChunks, RenderOrigin, TerrainOrigin},
    systems::closeup::CloseupCamera,
};
use bevy_camera::visibility::NoFrustumCulling;
use bevy_light::NotShadowCaster;

use common::grid::RISE;

/// The sea's surface, rendered: where ground standing exactly at sea
/// level is drawn (`common_bevy::surface::height_y` of zero), so the shore
/// is where the ground's own height crosses zero, the coast the world
/// models. The shelf falls away from the coast too gently for a plane any
/// lower to say where a shore is.
pub const SEA_LEVEL_Y: f32 = RISE;

/// How far out the sea is drawn: the reach, which its horizon never
/// passes.
fn water_extent() -> f32 {
    common_bevy::summary::reach_wu()
}

/// How far out the sea is seen through. Past it the sea is solid, so
/// land the horizon hides does not show through the water before it: no
/// further than the horizon of a camera a few units over the water.
const CLEAR_TO: f32 = 1000.0;

/// The spokes of the sea's disc, and how much wider each ring is than the
/// one inside it: a ring is flat across, so the curve it stands in for
/// sags under it by the square of its width.
const SPOKES: u32 = 256;
const RING_GROWTH: f32 = 1.1;

/// A level ring from `inner` to `outer` about the origin, in rings each
/// wider than the last from `first` wide; a disc where `inner` is zero.
/// Its outer rings are drawn first, so where the curve folds the far sea
/// under the near, the near is laid over it.
fn ring(inner: f32, outer: f32, first: f32) -> Mesh {
    let mut radii = vec![inner];
    let mut wide = first;
    while *radii.last().expect("a radius") < outer {
        let next = radii.last().expect("a radius") + wide;
        radii.push(if next + wide * 0.5 > outer { outer } else { next });
        wide *= RING_GROWTH;
    }
    let mut positions = Vec::new();
    for radius in &radii {
        for spoke in 0..SPOKES {
            let (sin, cos) = (spoke as f32 / SPOKES as f32 * std::f32::consts::TAU).sin_cos();
            positions.push([radius * cos, 0.0, radius * sin]);
        }
    }
    let mut indices = Vec::new();
    for band in (0..radii.len() as u32 - 1).rev() {
        for spoke in 0..SPOKES {
            let next = (spoke + 1) % SPOKES;
            let (a, b, c, d) = (band * SPOKES + spoke, band * SPOKES + next, (band + 1) * SPOKES + spoke, (band + 1) * SPOKES + next);
            indices.extend([a, c, b, b, c, d]);
        }
    }
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; positions.len()])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0, 0.0]; positions.len()])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, vec![[0.0, 0.0]; positions.len()])
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_indices(Indices::U32(indices))
}

/// Marker for the water surface entity.
#[derive(Component)]
struct WaterSurface;

/// The materials the lakes and rivers the mesh regions build are drawn
/// with: the sea's water, with the rim of its surf and none of its
/// breakers, lit by the cel light as the ground is, so it holds its blue
/// from every angle; and the same made solid for a fall's face, which is
/// drawn whole and stands in the depth pass, so the lines are drawn round
/// the fall and never round what stands behind it, and is cut in both
/// passes where its sides are torn (`shaders/falls.wesl`). The rivers and
/// lakes past the tiles are drawn whole too: no bed is drawn under them,
/// and the tiles' water is solid where it meets them.
#[derive(Resource)]
pub struct WaterMaterial(pub Handle<Water>, pub Handle<Water>);

pub type Water = ExtendedMaterial<StandardMaterial, Level>;

/// A level face over the standard material it is lit as, by the cel
/// light, and placed on the world's curve (`systems::curve`): water is
/// drawn as far as the land is, so it bends with it. Its surf is drawn
/// over it by the shore map (`shaders/water.wesl`). The bed under it and
/// the rim round what stands in it are read from the depth prepass: only
/// blended water has the ground under it there, so a solid one shows
/// neither.
#[derive(Asset, AsBindGroup, TypePath, Debug, Clone, Default)]
pub struct Level {
    #[uniform(100)]
    surf: Surf,
    /// How far the sea round the player lies from its shore, and how open
    /// the sea off it is ([`Shore`]).
    #[texture(101, dimension = "2d_array")]
    #[sampler(102)]
    shore: Handle<Image>,
    /// How deep the sea stands over the ground round the player ([`Bed`]).
    #[texture(103)]
    #[sampler(104)]
    bed: Handle<Image>,
    /// The land's horizons (`plugins::horizon::HorizonCells`).
    #[texture(105, dimension = "2d_array", sample_type = "float", filterable = false)]
    horizon: Handle<Image>,
}

/// How much of the surf a water takes, each none to whole, and the origin
/// its shards are laid on the world's tiles from, so they hold through a
/// rebase: `lap` the foam along everything the water meets, `swell` the
/// shallows' lighter tone and the breakers coming in over them.
#[derive(Clone, Copy, Debug, Default, ShaderType)]
struct Surf {
    origin: TerrainOrigin,
    lap: f32,
    swell: f32,
    /// How far inland and how far out to sea the shore map tells
    /// distance, in world units.
    reach: Vec2,
    /// The tile the bed map is centred on, then the tiles to one of its
    /// texels and the depth its fullest tells, in world units.
    bed: IVec2,
    bed_told: Vec2,
    /// The swell's waves ([`Swell`]), then each one's height and the depth
    /// the swell deepens over.
    waves: [Vec4; 2],
    swell_told: Vec4,
    /// The strip the tiles' ground morphs across ([`Level::meet`]).
    seam: Vec4,
    /// Each level of the shore map: the tile it is centred on, then the
    /// tiles to one of its texels, none before it is first read.
    shores: [IVec4; SHORE_GRAINS.len()],
}

impl Level {
    fn surfed(lap: f32, swell: f32, shore: Handle<Image>, bed: Handle<Image>, horizon: Handle<Image>) -> Self {
        let surf = Surf {
            origin: TerrainOrigin::default(),
            lap,
            swell,
            reach: Vec2::new(SHORE_LAND, SHORE_SEA),
            bed: IVec2::ZERO,
            bed_told: Vec2::new(BED_GRAIN as f32, BED_DEEPEST),
            waves: Swell::about(TerrainOrigin::default()).waves,
            swell_told: Vec4::new(SWELLS[0].3, SWELLS[1].3, SWELL_DEEPENS, 0.0),
            seam: Vec4::ZERO,
            shores: [IVec4::ZERO; SHORE_GRAINS.len()],
        };
        Self { surf, shore, bed, horizon }
    }

    /// The strip the tiles' ground morphs across, which the water over it
    /// shows less of its bed across: the centre of its circle as rendered,
    /// then how far out the morph begins and how far out it is done. The
    /// tiles' water alone has one; the sea lies on over the level past it.
    pub fn seam(&self) -> Vec4 {
        self.surf.seam
    }

    pub fn meet(&mut self, seam: Vec4) {
        self.surf.seam = seam;
    }
}

/// The swell's waves: each one's length from crest to crest in world
/// units, the seconds a crest takes to pass, the bearing it travels on in
/// degrees from x toward z, and how far it lifts the water at its crest.
/// Small: enough that open water is felt to move. The long wave passes as
/// often as a breaker comes in (`shaders/sea.wesl`).
const SWELLS: [(f32, f32, f32, f32); 2] = [(36.0, 6.0, 20.0, 0.2), (23.0, 4.7, 48.0, 0.09)];
/// The depth of water the swell comes to two thirds of its height over,
/// in world units: it is higher the deeper the sea, and nothing at the
/// shore.
const SWELL_DEEPENS: f32 = 14.0;

/// The swell as it stands about the render origin: each wave's turn for a
/// world unit along x and along z, its turn in a second, and the turn it
/// stands at over the origin's tile, which is taken whole in doubles so a
/// wave keeps its place however far out the origin is. The shader lifts
/// the sea's face by these (`shaders/sea.wesl`) and [`Sea`] lifts what
/// floats by the same rule.
#[derive(Resource, Clone, Copy, Debug)]
pub struct Swell {
    waves: [Vec4; 2],
}

impl Swell {
    fn about(origin: TerrainOrigin) -> Self {
        let (q, r) = (origin.tile.x as f64, origin.tile.y as f64);
        let radius = origin.radius as f64;
        let (x, z) = (1.5 * radius * q, 3f64.sqrt() * radius * (r + q / 2.0));
        let waves = SWELLS.map(|(long, seconds, bearing, _)| {
            let (sin, cos) = bearing.to_radians().sin_cos();
            let turn = std::f32::consts::TAU / long;
            let (along_x, along_z) = (turn * cos, turn * sin);
            let stands = (along_x as f64 * x + along_z as f64 * z).rem_euclid(std::f64::consts::TAU);
            Vec4::new(along_x, along_z, std::f32::consts::TAU / seconds, stands as f32)
        });
        Self { waves }
    }

    /// How far the swell lifts a sea standing `deep` over its bed at the
    /// rendered point `xz`, at the shader's `time`.
    fn lift(&self, xz: Vec2, deep: f32, time: f32) -> f32 {
        let share = 1.0 - (-deep / SWELL_DEEPENS).exp();
        let lifted: f32 = self.waves.iter().zip(SWELLS).map(|(wave, (.., high))| high * (wave.x * xz.x + wave.y * xz.y + wave.w - wave.z * time).sin()).sum();
        share * lifted
    }
}

/// How the breakers come in and how the sea's face is let lie flat far
/// off, as `shaders/sea.wesl` has each: how far out they rise from, how
/// many stand in that, the seconds one takes to come in, how high one
/// stands, and how much of the way to the next its face and its back take;
/// and how far from the view the sea's face begins to lie flat, and is.
const SURF_REACH: f32 = 36.0;
const BREAKERS: f32 = 2.0;
const BREAKER_SECONDS: f32 = 12.0;
const WALL: f32 = 0.4;
const WALL_FACE: f32 = 0.07;
const WALL_BACK: f32 = 0.5;
const FADE_FROM: f32 = 300.0;
const FADE_TO: f32 = 600.0;

/// How far a breaker stands the water up `far` out from the shore at the
/// shader's `time`, as `reared` in `shaders/sea.wesl` does.
fn reared(far: f32, time: f32) -> f32 {
    let out = far / SURF_REACH;
    if out <= 0.0 || out >= 1.0 {
        return 0.0;
    }
    let eased = |from: f32, to: f32, x: f32| {
        let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let behind = (BREAKERS * (out + time / BREAKER_SECONDS)).rem_euclid(1.0);
    let back = (1.0 - behind / WALL_BACK).max(0.0);
    let stood = (1.0 - eased(0.45, 1.0, out)) * eased(0.03, 0.2, out);
    WALL * stood * (back * back).max(eased(1.0 - WALL_FACE, 1.0, behind))
}

/// The sea's surface as it is drawn, for whatever rides it: a body afloat
/// and the camera on it.
#[derive(SystemParam)]
pub struct Sea<'w, 's> {
    bed: Res<'w, Bed>,
    shore: Res<'w, Shore>,
    swell: Res<'w, Swell>,
    origin: Res<'w, RenderOrigin>,
    map: Res<'w, Map>,
    time: Res<'w, Time>,
    viewed: Query<'w, 's, &'static VisualPosition, With<Viewed>>,
}

impl Sea<'_, '_> {
    /// How far the sea's surface stands over its level at the rendered point
    /// `at`, in world units, by the rule its face is drawn by
    /// (`shaders/water_vertex.wesl`): the swell and the breakers, let lie
    /// flat far from the actor seen as, which the view stands a boom from.
    /// Nothing where the water there stands above the sea, which no swell
    /// crosses.
    pub fn lift(&self, at: Vec3) -> f32 {
        let here = self.origin.tile_at(&self.map, at);
        if self.map.water_at(here.q, here.r).is_some_and(|surface| surface > 0) {
            return 0.0;
        }
        let origin = TerrainOrigin::of(&self.origin);
        let deep = self.bed.deep(origin, at.xz());
        let (far, open) = self.shore.told(origin, at.xz());
        let time = self.time.elapsed_secs_wrapped();
        let off = self.viewed.single().map_or(0.0, |viewed| viewed.current().xz().distance(at.xz()));
        let shown = 1.0 - ((off - FADE_FROM) / (FADE_TO - FADE_FROM)).clamp(0.0, 1.0);
        (self.swell.lift(at.xz(), deep, time) + reared(far, time) * open) * shown * shown * (3.0 - 2.0 * shown)
    }

    /// How far the swell lifts the actor `typ` names, drawn at `at`:
    /// [`Self::lift`] where it floats, nothing where it stands.
    pub fn floats(&self, at: Vec3, typ: Option<&EntityType>, status: Option<&Status>) -> f32 {
        let draft = ActorIdentity::draft_of(typ, status);
        if swimming(Position::new(self.origin.tile(), at), draft, &self.map) { self.lift(at) } else { 0.0 }
    }
}

/// The bed map's side in texels and the tiles to a texel: the sea is
/// coloured by its depth this far round the player and is deep past it.
const BED_TEXELS: i32 = 256;
const BED_GRAIN: i32 = 4;
/// The depth the map's fullest texel tells, in world units: all the
/// sea's colour changes by is shallower.
const BED_DEEPEST: f32 = 48.0;
/// The texels the map comes to its edge over, where it reads as the
/// deepest.
const BED_EDGE: f32 = 16.0;
/// How far the player strays from the map's centre before it is centred
/// on them again, in tiles, and how often it is read: ground arrives for
/// minutes after a world is entered, and no one says when.
const BED_STRAY: i32 = 96;
const BED_EVERY: Duration = Duration::from_secs(2);

/// How deep the sea stands over the ground round the player, straight
/// down, a texel to `BED_GRAIN` tiles: what the sea's colour goes by. The
/// depth a view reads off the screen is along its line of sight, which
/// looking across the water runs past a shelf's lip to the deep floor
/// behind it and draws the lip's outline on the surface. Read from the
/// tiles where they are held and the far summaries past them, the finest
/// held, off the frame.
#[derive(Resource)]
pub struct Bed {
    map: Handle<Image>,
    centre: Option<(i32, i32)>,
    /// The texels the map holds, for [`Bed::deep`].
    texels: Vec<u8>,
    reading: Option<Task<((i32, i32), Vec<u8>)>>,
    /// When it was last read, on the real clock.
    read: Duration,
}

impl Bed {
    /// How deep the sea stands over the ground under the rendered point
    /// `xz`, in world units: the map read as the shader reads it (`column`
    /// in `shaders/sea.wesl`), the deepest it tells before the first reading
    /// and past its edge.
    fn deep(&self, origin: TerrainOrigin, xz: Vec2) -> f32 {
        let Some(centre) = self.centre else { return BED_DEEPEST };
        let (at, inside) = placed(origin, xz, centre, BED_GRAIN, BED_TEXELS);
        let [told] = between(&self.texels, BED_TEXELS, at);
        BED_DEEPEST * (1.0 + (told - 1.0) * (inside / BED_EDGE).clamp(0.0, 1.0))
    }
}

/// Where the rendered point `xz` falls among the texels of a map `side`
/// across, `grain` tiles to one, centred on the tile `centre`; and how many
/// of them inside its nearest edge.
fn placed(origin: TerrainOrigin, xz: Vec2, centre: (i32, i32), grain: i32, side: i32) -> (Vec2, f32) {
    let q = xz.x / (1.5 * origin.radius);
    let r = xz.y / (3f32.sqrt() * origin.radius) - 0.5 * q;
    let size = side as f32;
    let at = (Vec2::new(q, r) + (origin.tile - IVec2::new(centre.0, centre.1)).as_vec2()) / grain as f32 + 0.5 * size + 0.5;
    (at, at.x.min(at.y).min(size - at.x).min(size - at.y))
}

/// The `PARTS` a map `side` texels across tells at `at` among them, read
/// between texels as a sampler reads it.
fn between<const PARTS: usize>(texels: &[u8], side: i32, at: Vec2) -> [f32; PARTS] {
    // A texel's reading stands at its middle.
    let from = (at - 0.5).clamp(Vec2::ZERO, Vec2::splat(side as f32 - 1.0));
    let (low, share) = (from.floor().as_ivec2(), from.fract());
    std::array::from_fn(|part| {
        let texel = |i: i32, j: i32| texels[(i.min(side - 1) + j.min(side - 1) * side) as usize * PARTS + part] as f32 / 255.0;
        let along = |j: i32| texel(low.x, j) + (texel(low.x + 1, j) - texel(low.x, j)) * share.x;
        along(low.y) + (along(low.y + 1) - along(low.y)) * share.y
    })
}

/// The bed map's texels about the tile `centre`, row by row along r: the
/// sea's depth over each texel's tile as a share of `BED_DEEPEST`, none
/// over land. Ground `height` does not hold reads as the deepest.
fn bed_texels(height: &dyn Fn(i32, i32) -> Option<f32>, centre: (i32, i32)) -> Vec<u8> {
    let half = BED_TEXELS / 2;
    (0..BED_TEXELS)
        .flat_map(|j| (0..BED_TEXELS).map(move |i| (i, j)))
        .map(|(i, j)| match height(centre.0 + (i - half) * BED_GRAIN, centre.1 + (j - half) * BED_GRAIN) {
            Some(levels) => (((WATERLINE - levels) * RISE / BED_DEEPEST).clamp(0.0, 1.0) * 255.0).round() as u8,
            None => 255,
        })
        .collect()
}

/// Reads the bed map about the player, off the frame, every while and as
/// they stray from its centre, and hands every water the tile it is
/// centred on as each reading lands.
fn read_bed(
    mut bed: ResMut<Bed>,
    map: Res<Map>,
    (reliefs, solved): (Res<crate::systems::relief::Reliefs>, Res<crate::systems::far::Solved>),
    player: Query<&Loc, With<Viewed>>,
    time: Res<Time<Real>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<Water>>,
) {
    if let Some(task) = &mut bed.reading {
        let Some((centre, texels)) = block_on(future::poll_once(task)) else { return };
        bed.reading = None;
        if bed.texels != texels {
            bed.texels.clone_from(&texels);
            if let Some(mut image) = images.get_mut(&bed.map) {
                image.data = Some(texels);
            }
        }
        if bed.centre != Some(centre) {
            bed.centre = Some(centre);
            for (_, material) in materials.iter_mut() {
                material.extension.surf.bed = IVec2::new(centre.0, centre.1);
            }
        }
        return;
    }
    let now = time.elapsed();
    if bed.centre.is_some() && now - bed.read < BED_EVERY {
        return;
    }
    let Ok(loc) = player.single() else { return };
    bed.read = now;
    // A map that has not strayed is read again about the same tile, so
    // its texels keep their places and only what arrived changes.
    let centre = bed.centre.filter(|&(q, r)| {
        let (dq, dr) = (loc.q - q, loc.r - r);
        dq.abs().max(dr.abs()).max((dq + dr).abs()) <= BED_STRAY
    });
    let centre = centre.unwrap_or((loc.q, loc.r));
    let (map, far) = (map.clone(), reliefs.ground(&solved));
    bed.reading = Some(AsyncComputeTaskPool::get().spawn(async move {
        let height = |q: i32, r: i32| map.ground_at(q, r).map(|ground| ground.height()).or_else(|| far.height(q, r)).map(|height| height as f32);
        (centre, bed_texels(&height, centre))
    }));
}

/// The shore map's levels, the finest first: the tiles to a texel of
/// each. The first tells the shore a tile at a time as far as the tiles
/// are drawn, and the last further than a breaker is wide enough to be
/// seen from.
const SHORE_GRAINS: [i32; 2] = [1, 8];
/// How far the player strays from a level's centre before it is read
/// again about them, in its texels.
const SHORE_STRAY: i32 = 24;
/// A level's side, in texels: the first reaches as far as the tiles are
/// drawn however the player has strayed from its centre.
const SHORE_SIDE: i32 = 2 * ((common_bevy::summary::TILES_REACH_WU / 1.5) as i32 + SHORE_STRAY + 1);
/// How long a level waits between readings while more ground arrives.
const SHORE_EVERY: Duration = Duration::from_secs(2);
/// How far inland and how far out to sea the map tells distance, in world
/// units: past either it says only that the shore is far.
const SHORE_LAND: f32 = 8.0;
const SHORE_SEA: f32 = 56.0;
/// How open the sea off a shore is goes by the furthest from every shore
/// the water straight out from it comes, in world units: none of the surf
/// where that is no more than the first, the middle of a strait, and the
/// whole of it from the second. The water is followed out a step at a
/// time.
const FETCH: (f32, f32) = (24.0, 96.0);
const FETCH_STEP: f32 = 4.0;
/// The height the sea stands at, in levels: `SEA_LEVEL_Y` as a tile's
/// ground is measured.
const WATERLINE: f32 = 0.0;

/// How far the sea round the player lies from its shore, and how open the
/// sea off that shore is: what the surf is drawn by, in levels each wider
/// and coarser than the last ([`SHORE_GRAINS`]), so it is drawn off the
/// player's own shore and off the islands across the water by one rule. A
/// bed's depth says nothing of the shore where the bed falls a hand's
/// width in a tile, so the waterline, its foam and the breakers go by
/// distance, which is smooth where depth is nearly level. A breaker comes
/// in from the open sea, as strong as the water it crossed is wide: a
/// strait between two islands has no surf, and a sound some. Read from the
/// tiles where they are held and the far ground past them, off the frame,
/// about the player, again as they stray and as ground arrives.
#[derive(Resource)]
pub struct Shore {
    map: Handle<Image>,
    levels: [ShoreLevel; SHORE_GRAINS.len()],
}

/// The texels a level of the shore map comes to its edge over, where the
/// next wider one tells.
const SHORE_EDGE: f32 = 8.0;

impl Shore {
    /// How far out to sea from its shore the rendered point `xz` lies, and
    /// how open the sea off that shore is, as `shored` in `shaders/sea.wesl`
    /// reads them.
    fn told(&self, origin: TerrainOrigin, xz: Vec2) -> (f32, f32) {
        self.levels.iter().zip(SHORE_GRAINS).rev().fold((SHORE_SEA, 1.0), |shore, (level, grain)| {
            let Some(centre) = level.centre else { return shore };
            let (at, inside) = placed(origin, xz, centre, grain, SHORE_SIDE);
            let share = ((inside - 0.5) / SHORE_EDGE).clamp(0.0, 1.0);
            if share <= 0.0 {
                return shore;
            }
            let [far, open] = between(&level.texels, SHORE_SIDE, at);
            let far = far * (SHORE_LAND + SHORE_SEA) - SHORE_LAND;
            (shore.0 + (far - shore.0) * share, shore.1 + (open - shore.1) * share)
        })
    }
}

/// A level of the shore map: the tile it is centred on and the texels it
/// holds, for [`Shore::told`], its reading as it is made, when that was
/// asked for, and how much ground was held then, in chunks and in far
/// islands.
#[derive(Default)]
struct ShoreLevel {
    centre: Option<(i32, i32)>,
    texels: Vec<u8>,
    reading: Option<Task<((i32, i32), Vec<u8>)>>,
    read: Duration,
    counted: (usize, usize),
}

/// A level of the shore map about the tile `centre`, `grain` tiles to a
/// texel, row by row along r, two parts to a texel. The first is how far
/// the texel's tile lies from where the ground crosses the waterline, out
/// to sea above the middle of the range and inland below it, by
/// `SHORE_LAND` and `SHORE_SEA`. The second is how open the sea off its
/// shore is, none to whole: how far from every shore the water straight
/// out to sea from it comes, by `FETCH`. The shore crosses the line
/// between a dry texel and a wet one at the tile where the ground there
/// crosses the waterline, and runs straight from one such crossing to the
/// next across each three texels that meet. A tile `height` does not hold
/// reads as far out to sea, and open.
fn shore_texels(height: &dyn Fn(i32, i32) -> Option<f32>, centre: (i32, i32), grain: i32) -> Vec<u8> {
    let n = SHORE_SIDE;
    let half = n / 2;
    let at = |i: i32, j: i32| (i + j * n) as usize;
    let held = |i: i32, j: i32| i >= 0 && j >= 0 && i < n && j < n;
    let tile = |i: i32, j: i32| (centre.0 + (i - half) * grain, centre.1 + (j - half) * grain);
    let place = |i: i32, j: i32| {
        let (dq, dr) = (((i - half) * grain) as f32, ((j - half) * grain) as f32);
        Vec2::new(1.5 * dq, 3f32.sqrt() * (dr + dq / 2.0)) * common::grid::HEX_RADIUS
    };
    let heights: Vec<Option<f32>> = (0..n).flat_map(|j| (0..n).map(move |i| (i, j))).map(|(i, j)| tile(i, j)).map(|(q, r)| height(q, r)).collect();
    let around = |i: i32, j: i32| qrz::DIRECTIONS.iter().map(move |d| (i + d.q, j + d.r)).filter(move |&(a, b)| held(a, b));
    let wet = |height: f32| height < WATERLINE;

    // Where the shore crosses the line from one texel to one beside it:
    // the line is halved until the crossing lies between two tiles.
    let crossing = |(i, j): (i32, i32), (a, b): (i32, i32)| -> Option<Vec2> {
        let (mut from, mut to) = ((0, heights[at(i, j)]?), (grain, heights[at(a, b)]?));
        if wet(from.1) == wet(to.1) {
            return None;
        }
        while to.0 - from.0 > 1 {
            let along = (from.0 + to.0) / 2;
            let (q, r) = tile(i, j);
            let stands = height(q + (a - i) * along, r + (b - j) * along)?;
            *(if wet(stands) == wet(from.1) { &mut from } else { &mut to }) = (along, stands);
        }
        let share = (from.0 as f32 + (from.1 - WATERLINE) / (from.1 - to.1)) / grain as f32;
        Some(place(i, j).lerp(place(a, b), share))
    };
    // Where a piece of the shore comes nearest a place.
    let nearest = |p: Vec2, (a, b, _): (Vec2, Vec2, Vec2)| {
        let run = b - a;
        a + run * ((p - a).dot(run) / run.length_squared().max(1e-12)).clamp(0.0, 1.0)
    };

    let mut far = vec![f32::INFINITY; (n * n) as usize];
    // The piece of shore nearest each texel: its two ends, and the way out
    // to sea from it, as long as a texel is wide.
    let mut shore = vec![(Vec2::ZERO, Vec2::ZERO, Vec2::ZERO); (n * n) as usize];
    // Distances are never negative, so their bits order as they do.
    let mut heap = BinaryHeap::new();
    for j in 0..n - 1 {
        for i in 0..n - 1 {
            for three in [[(i, j), (i + 1, j), (i, j + 1)], [(i + 1, j + 1), (i, j + 1), (i + 1, j)]] {
                let mut ends = [(0, 1), (1, 2), (2, 0)].into_iter().filter_map(|(a, b)| crossing(three[a], three[b]));
                let (Some(from), Some(to)) = (ends.next(), ends.next()) else { continue };
                let across = (to - from).perp();
                let sea = three.iter().map(|&(a, b)| (place(a, b) - from).dot(across) * if heights[at(a, b)].is_some_and(wet) { 1.0 } else { -1.0 }).sum::<f32>();
                let piece = (from, to, across.normalize_or_zero() * sea.signum() * grain as f32);
                for (a, b) in three {
                    let d = place(a, b).distance(nearest(place(a, b), piece));
                    if d < far[at(a, b)] {
                        far[at(a, b)] = d;
                        shore[at(a, b)] = piece;
                        heap.push(Reverse((d.to_bits(), a, b)));
                    }
                }
            }
        }
    }
    // Each texel tells those beside it of its shore, the nearest first, as
    // far out as anything is asked of it.
    while let Some(Reverse((bits, i, j))) = heap.pop() {
        if f32::from_bits(bits) > far[at(i, j)] {
            continue;
        }
        let piece = shore[at(i, j)];
        for (a, b) in around(i, j) {
            if heights[at(a, b)].is_none() {
                continue;
            }
            let d = place(a, b).distance(nearest(place(a, b), piece));
            if d < far[at(a, b)] && d <= FETCH.1 {
                far[at(a, b)] = d;
                shore[at(a, b)] = piece;
                heap.push(Reverse((d.to_bits(), a, b)));
            }
        }
    }
    let out: Vec<f32> = heights
        .iter()
        .zip(&far)
        .map(|(height, &far)| match height {
            Some(h) if wet(*h) => far,
            Some(_) => -far,
            None => f32::INFINITY,
        })
        .collect();
    let open: Vec<f32> = (0..n)
        .flat_map(|j| (0..n).map(move |i| (i, j)))
        .map(|(i, j)| {
            let own = out[at(i, j)];
            if !own.is_finite() || own >= SHORE_SEA {
                return 1.0;
            }
            // Straight out to sea: away from the shore nearest this texel,
            // and on the shore itself the way it faces. The way the
            // distance grows runs along a strait at its middle.
            let piece = shore[at(i, j)];
            let away = (place(i, j) - nearest(place(i, j), piece)) * own.signum() + piece.2;
            let Some(seaward) = away.try_normalize() else { return f32::NAN };
            let mut reached = own;
            for step in 1..=((FETCH.1 + SHORE_LAND) / FETCH_STEP) as i32 {
                let off = (place(i, j) + seaward * FETCH_STEP * step as f32) / (common::grid::HEX_RADIUS * grain as f32);
                let dq = off.x / 1.5;
                let (a, b) = (half + dq.round() as i32, half + (off.y / 3f32.sqrt() - dq / 2.0).round() as i32);
                let told = if held(a, b) { out[at(a, b)] } else { f32::INFINITY };
                // The far shore: the water ends there.
                if told < 0.0 && reached > 0.0 {
                    break;
                }
                reached = reached.max(told);
                if reached >= FETCH.1 {
                    break;
                }
            }
            ((reached - FETCH.0) / (FETCH.1 - FETCH.0)).clamp(0.0, 1.0)
        })
        .collect();
    // The shore's turns are a tile's own corners, so the distance from it
    // ripples along it by a share of a tile: each texel is evened with the
    // six round it, and a line drawn at one distance runs smooth. A texel
    // with no way out to sea of its own is as open as those round it.
    let evened = |told: &[f32], i: i32, j: i32| {
        let own = told[at(i, j)];
        let (sum, count) = around(i, j).map(|(a, b)| told[at(a, b)]).filter(|d| d.is_finite()).fold((0.0, 0.0), |(sum, count), d| (sum + d, count + 1.0));
        match (own.is_nan(), count > 0.0) {
            (true, true) => sum / count,
            (false, true) if own.is_finite() => 0.5 * own + 0.5 * sum / count,
            _ => own,
        }
    };
    (0..n)
        .flat_map(|j| (0..n).map(move |i| (i, j)))
        .flat_map(|(i, j)| {
            let far = ((evened(&out, i, j) + SHORE_LAND) / (SHORE_LAND + SHORE_SEA)).clamp(0.0, 1.0);
            // A texel with nothing round it to say is open.
            let open = Some(evened(&open, i, j)).filter(|open| !open.is_nan()).unwrap_or(1.0);
            [(far * 255.0).round() as u8, (open * 255.0).round() as u8]
        })
        .collect()
}

/// Reads each level of the shore map again about the player as they stray
/// from its centre and as ground arrives, off the frame, and hands every
/// water the tile it is centred on as each reading lands.
#[allow(clippy::too_many_arguments)]
fn read_shore(
    mut shore: ResMut<Shore>,
    map: Res<Map>,
    loaded: Res<LoadedChunks>,
    (reliefs, solved): (Res<crate::systems::relief::Reliefs>, Res<crate::systems::far::Solved>),
    player: Query<&Loc, With<Viewed>>,
    time: Res<Time<Real>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<Water>>,
) {
    let now = time.elapsed();
    let shore = &mut *shore;
    for (k, (level, &grain)) in shore.levels.iter_mut().zip(&SHORE_GRAINS).enumerate() {
        if let Some(task) = &mut level.reading {
            let Some((centre, texels)) = block_on(future::poll_once(task)) else { continue };
            level.reading = None;
            level.centre = Some(centre);
            if let Some(mut image) = images.get_mut(&shore.map) {
                if let Some(data) = &mut image.data {
                    data[k * texels.len()..][..texels.len()].copy_from_slice(&texels);
                }
            }
            level.texels = texels;
            for (_, material) in materials.iter_mut() {
                material.extension.surf.shores[k] = IVec4::new(centre.0, centre.1, grain, 0);
            }
            continue;
        }
        let Ok(loc) = player.single() else { return };
        let strayed = level.centre.is_none_or(|(q, r)| {
            let (dq, dr) = (loc.q - q, loc.r - r);
            dq.abs().max(dr.abs()).max((dq + dr).abs()) > SHORE_STRAY * grain
        });
        if !strayed && now - level.read < SHORE_EVERY {
            continue;
        }
        let far = reliefs.ground(&solved);
        let counted = (loaded.chunks.len(), far.len());
        if !strayed && counted == level.counted {
            continue;
        }
        (level.read, level.counted) = (now, counted);
        let (map, centre) = (map.clone(), (loc.q, loc.r));
        level.reading = Some(AsyncComputeTaskPool::get().spawn(async move {
            let height = |q: i32, r: i32| map.ground_at(q, r).map(|ground| ground.height()).or_else(|| far.height(q, r)).map(|height| height as f32);
            (centre, shore_texels(&height, centre, grain))
        }));
    }
}

impl MaterialExtension for Level {
    fn vertex_shader() -> ShaderRef {
        "shaders/water_vertex.wesl".into()
    }
    fn prepass_vertex_shader() -> ShaderRef {
        "shaders/water_vertex.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/water.wesl".into()
    }
    fn prepass_fragment_shader() -> ShaderRef {
        "shaders/water_prepass.wesl".into()
    }
    /// A vertex's place alone, in every pass: a level face has one normal.
    fn specialize(
        _pipeline: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        _key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.vertex.buffers = vec![layout.0.get_layout(&[Mesh::ATTRIBUTE_POSITION.at_shader_location(0), Mesh::ATTRIBUTE_UV_0.at_shader_location(2), Mesh::ATTRIBUTE_UV_1.at_shader_location(3)])?];
        Ok(())
    }
}

pub struct WaterPlugin;

impl Plugin for WaterPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<Water>::default());
        app.add_systems(Startup, setup_water_surface);
        // The plane never lags a frame behind and reveals its own edge at
        // the horizon.
        app.add_systems(PostUpdate, follow_camera.in_set(crate::systems::camera::Follows));
        app.add_systems(Update, (follow_origin.run_if(resource_changed::<RenderOrigin>), read_shore, read_bed));
    }
}

fn setup_water_surface(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<Water>>,
    mut images: ResMut<Assets<Image>>,
    horizon: Res<crate::plugins::horizon::HorizonCells>,
) {
    let horizon = &horizon.0;
    // Far out to sea everywhere, and open, until the first reading lands.
    let size = Extent3d { width: SHORE_SIDE as u32, height: SHORE_SIDE as u32, depth_or_array_layers: SHORE_GRAINS.len() as u32 };
    let mut image = Image::new_fill(size, TextureDimension::D2, &[255, 255], TextureFormat::Rg8Unorm, RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD);
    image.texture_view_descriptor = Some(TextureViewDescriptor { dimension: Some(TextureViewDimension::D2Array), ..default() });
    image.sampler = ImageSampler::linear();
    let shore = images.add(image);
    commands.insert_resource(Shore { map: shore.clone(), levels: default() });
    // Deep everywhere until the first reading lands.
    let size = Extent3d { width: BED_TEXELS as u32, height: BED_TEXELS as u32, depth_or_array_layers: 1 };
    let mut image = Image::new_fill(size, TextureDimension::D2, &[255], TextureFormat::R8Unorm, RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD);
    image.sampler = ImageSampler::linear();
    let bed = images.add(image);
    commands.insert_resource(Bed { map: bed.clone(), centre: None, texels: vec![255; (BED_TEXELS * BED_TEXELS) as usize], reading: None, read: Duration::ZERO });
    commands.insert_resource(Swell::about(TerrainOrigin::default()));

    // Narrow rings near, where the swell and the breakers are seen close.
    let near = meshes.add(ring(0.0, CLEAR_TO, 1.5));
    let far = meshes.add(ring(CLEAR_TO, water_extent(), CLEAR_TO * (RING_GROWTH - 1.0)));

    let clear = StandardMaterial {
        base_color: Color::srgba(0.07, 0.26, 0.42, 0.78),
        alpha_mode: AlphaMode::Blend,
        // Seen from below when the camera dips under the waterline.
        double_sided: true,
        cull_mode: None,
        ..default()
    };
    let sea = materials.add(Water { base: clear.clone(), extension: Level::surfed(1.0, 1.0, shore.clone(), bed.clone(), horizon.clone()) });
    // A river is shallow from bank to bank, and breakers would cover it.
    let inland = materials.add(Water { base: clear, extension: Level::surfed(1.0, 0.0, shore.clone(), bed.clone(), horizon.clone()) });
    let whole = StandardMaterial { base_color: Color::srgb(0.07, 0.26, 0.42), double_sided: true, cull_mode: None, ..default() };
    // Masked, or the depth pass runs no fragment shader and cuts nothing.
    let torn = StandardMaterial { alpha_mode: AlphaMode::Mask(0.5), ..whole.clone() };
    let falls = materials.add(Water { base: torn, extension: Level::surfed(0.0, 0.0, shore.clone(), bed.clone(), horizon.clone()) });
    commands.insert_resource(WaterMaterial(inland, falls));
    let solid = materials.add(Water { base: whole, extension: Level::surfed(0.0, 1.0, shore, bed, horizon.clone()) });

    for (mesh, material) in [(near, sea), (far, solid)] {
        commands.spawn((
            Mesh3d(mesh),
            MeshMaterial3d(material),
            Transform::from_xyz(0.0, SEA_LEVEL_Y, 0.0),
            // Re-centred on the camera in PostUpdate, after the visibility
            // pass has already culled against where it was: never culled.
            NoFrustumCulling,
            NotShadowCaster,
            WaterSurface,
        ));
    }
}

/// Keep the disc centred under the camera, where the curve it is ringed
/// for is centred. Y is fixed at the waterline: only XZ tracks.
fn follow_camera(
    camera: Query<&Transform, (With<Camera3d>, Without<WaterSurface>, Without<CloseupCamera>)>,
    mut water: Query<&mut Transform, With<WaterSurface>>,
) {
    let Ok(cam) = camera.single() else { return };
    for mut transform in &mut water {
        transform.translation.x = cam.translation.x;
        transform.translation.z = cam.translation.z;
        transform.translation.y = SEA_LEVEL_Y;
    }
}

/// Lays every water's shards, and the swell, from the render origin as it
/// moves.
fn follow_origin(origin: Res<RenderOrigin>, mut swell: ResMut<Swell>, mut materials: ResMut<Assets<Water>>) {
    let origin = TerrainOrigin::of(&origin);
    *swell = Swell::about(origin);
    for (_, material) in materials.iter_mut() {
        material.extension.surf.origin = origin;
        material.extension.surf.waves = swell.waves;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bed map tells the sea's depth over each texel's tile, none
    /// over land, deeper the lower the ground, and the deepest where the
    /// ground is not held.
    #[test]
    fn the_bed_map_tells_the_depth_over_its_tiles() {
        let centre = (40, -12);
        let height = |q: i32, _: i32| (q < centre.0 + 200).then_some(-((q - centre.0) as f32) / 10.0);
        let texels = bed_texels(&height, centre);
        let at = |i: i32| texels[(BED_TEXELS / 2 + i + (BED_TEXELS / 2) * BED_TEXELS) as usize];
        assert_eq!(at(-10), 0, "land stands under no sea");
        assert!(at(5) < at(20) && at(20) < at(40), "the lower the ground the deeper: {} {} {}", at(5), at(20), at(40));
        assert_eq!(at(60), 255, "ground no one holds reads as the deepest");
    }

    /// The swell keeps its place in the world through a rebase: a point
    /// is lifted alike whichever tile the world is drawn about, and far
    /// out as near.
    #[test]
    fn the_swell_holds_through_a_rebase() {
        let place = |tile: IVec2| Vec2::new(1.5 * tile.x as f32, 3f32.sqrt() * (tile.y as f32 + tile.x as f32 / 2.0));
        for far in [IVec2::ZERO, IVec2::new(114_000, -6_400)] {
            let (first, second) = (far, far + IVec2::new(7, -3));
            let at = Vec2::new(11.0, 4.5);
            let one = Swell::about(TerrainOrigin { tile: first, radius: 1.0 }).lift(at + place(second - first), 30.0, 12.0);
            let other = Swell::about(TerrainOrigin { tile: second, radius: 1.0 }).lift(at, 30.0, 12.0);
            assert!((one - other).abs() < 2e-3, "about {far:?}: {one} against {other}");
        }
    }

    /// Off a straight shore the map tells every tile how far it lies from
    /// the waterline, further the further out to sea, the same along the
    /// shore, and less than nothing inland.
    #[test]
    fn the_shore_map_tells_distance_from_a_straight_shore() {
        // The ground falls a quarter level a world unit along x and
        // crosses the waterline three units east of the centre.
        let height = |q: i32, _: i32| Some(WATERLINE - 0.25 * (1.5 * q as f32 - 3.0));
        let texels = shore_texels(&height, (0, 0), 1);
        let half = SHORE_SIDE / 2;
        let told = |q: i32, r: i32| texels[2 * ((q + half) + (r + half) * SHORE_SIDE) as usize] as f32 / 255.0 * (SHORE_LAND + SHORE_SEA) - SHORE_LAND;
        for q in 3..20 {
            // The shore is found where it crosses the lines between tiles,
            // so a tile beside it is told a little far: within half a unit.
            assert!((told(q, 0) - (1.5 * q as f32 - 3.0)).abs() <= 0.5, "tile {q} lies {} out, told {}", 1.5 * q as f32 - 3.0, told(q, 0));
            assert!(told(q + 1, 0) > told(q, 0), "further out to sea is further from the shore");
            assert!((told(q, 0) - told(q, 9)).abs() <= 0.3, "the same all along the shore: {} and {}", told(q, 0), told(q, 9));
        }
        assert!(told(0, 0) < 0.0 && told(-2, 0) < told(0, 0), "inland lies under nothing, and further inland further");
    }

    /// What floats goes by the shader's own numbers.
    #[test]
    fn the_breakers_are_the_ones_drawn() {
        let shader = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/shaders/sea.wesl")).unwrap();
        for (name, held) in [
            ("SURF_REACH", SURF_REACH),
            ("BREAKERS", BREAKERS),
            ("BREAKER_SECONDS", BREAKER_SECONDS),
            ("WALL", WALL),
            ("WALL_FACE", WALL_FACE),
            ("WALL_BACK", WALL_BACK),
            ("FADE_FROM", FADE_FROM),
            ("FADE_TO", FADE_TO),
            ("SHORE_EDGE", SHORE_EDGE),
            ("BED_EDGE", BED_EDGE),
        ] {
            let line = shader.lines().find_map(|line| line.strip_prefix(&format!("const {name}: f32 = "))).unwrap_or_else(|| panic!("the shader has no {name}"));
            assert_eq!(line.trim_end_matches(';').parse::<f32>().unwrap(), held, "{name}");
        }
    }

    /// A breaker stands up inside the surf and nowhere else, and one comes in
    /// over a point as often as the next.
    #[test]
    fn a_breaker_stands_in_the_surf_alone() {
        assert_eq!((reared(-1.0, 3.0), reared(SURF_REACH, 3.0)), (0.0, 0.0));
        let at = |time: f32| reared(0.4 * SURF_REACH, time);
        let highest = (0..600).map(|n| at(n as f32 * 0.01)).fold(0.0, f32::max);
        assert!(highest > 0.5 * WALL && highest <= WALL, "stands {highest}");
        assert!((at(1.3) - at(1.3 + BREAKER_SECONDS / BREAKERS)).abs() < 1e-4);
    }

    /// The shore read about a rendered point is the shore the texels tell.
    #[test]
    fn a_point_is_as_far_from_the_shore_as_its_tile() {
        let height = |q: i32, _: i32| Some(WATERLINE - 0.25 * (1.5 * q as f32 - 3.0));
        let levels = SHORE_GRAINS.map(|grain| ShoreLevel { centre: Some((0, 0)), texels: shore_texels(&height, (0, 0), grain), ..default() });
        let shore = Shore { map: Handle::default(), levels };
        let origin = TerrainOrigin { tile: IVec2::new(4, -2), radius: 1.0 };
        for q in 3..20 {
            let xz = Vec2::new(1.5 * (q - 4) as f32, 3f32.sqrt() * (2.0 + (q - 4) as f32 / 2.0));
            let (far, _) = shore.told(origin, xz);
            assert!((far - (1.5 * q as f32 - 3.0)).abs() <= 0.6, "tile {q} lies {} out, told {far}", 1.5 * q as f32 - 3.0);
        }
    }

    /// Every level tells one shore: a wider level's texel lies as far from
    /// it as the finest says its tile does.
    #[test]
    fn a_wider_level_tells_the_same_shore() {
        // A round island, its shore on no texel of either level.
        let height = |q: i32, r: i32| {
            let (x, z) = (1.5 * q as f32, 3f32.sqrt() * (r as f32 + q as f32 / 2.0));
            Some(0.1 * (150.3 - x.hypot(z)))
        };
        let grain = SHORE_GRAINS[1];
        let (fine, wide) = (shore_texels(&height, (0, 0), 1), shore_texels(&height, (0, 0), grain));
        let told = |texels: &[u8], i: i32, j: i32| texels[2 * ((i + SHORE_SIDE / 2) + (j + SHORE_SIDE / 2) * SHORE_SIDE) as usize] as f32 / 255.0 * (SHORE_LAND + SHORE_SEA) - SHORE_LAND;
        let reach = SHORE_SIDE / 2 / grain;
        let near: Vec<(f32, f32)> = (-reach..reach)
            .flat_map(|j| (-reach..reach).map(move |i| (i, j)))
            .map(|(i, j)| (told(&fine, i * grain, j * grain), told(&wide, i, j)))
            .filter(|(fine, _)| (0.0..40.0).contains(fine))
            .collect();
        assert!(near.len() > 40, "{} texels lie off the shore", near.len());
        for (fine, wide) in near {
            assert!((fine - wide).abs() < 2.0, "{fine} out by the finest, {wide} by the wider");
        }
    }

    /// The sea off a shore is open where nothing stands across it, not
    /// at all in a strait, and the more the wider the water between.
    #[test]
    fn a_strait_is_not_open_and_the_sea_is() {
        // Land west of the centre, and for `wide` tiles of sea past it
        // land again, or none.
        let open = |wide: Option<i32>| {
            let height = move |q: i32, _: i32| Some(if q < 0 || wide.is_some_and(|wide| q > wide) { 2.0 } else { -2.0 });
            let texels = shore_texels(&height, (0, 0), 1);
            let half = SHORE_SIDE / 2;
            move |q: i32| texels[2 * ((q + half) + half * SHORE_SIDE) as usize + 1]
        };
        let (sea, strait) = (open(None), open(Some((FETCH.0 / 1.5) as i32)));
        let sound = open(Some(((FETCH.0 + FETCH.1) / 1.5) as i32));
        for q in [-2, 1, 4] {
            assert_eq!(sea(q), 255, "tile {q} of an open shore");
            assert_eq!(strait(q), 0, "tile {q} of a strait");
            assert!(sound(q) > 0 && sound(q) < 255, "tile {q} of a sound: {}", sound(q));
        }
    }
}
