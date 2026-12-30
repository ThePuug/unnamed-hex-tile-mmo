pub mod origin;
pub use origin::{OffWorld, RenderOrigin, rebase_origin};

use bevy::{
    prelude::*,
    image::{ImageAddressMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor},
    mesh::{MeshVertexAttribute, MeshVertexBufferLayoutRef, VertexFormat},
    pbr::{ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline},
    render::render_resource::{encase, AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError},
    render::storage::ShaderBuffer,
    shader::ShaderRef,
};
use bimap::BiMap;
use std::collections::{HashMap, HashSet};

#[cfg(feature = "admin")]
use std::sync::Arc;


use common_bevy::chunk::ChunkId;
use common_bevy::moment::Moment;
use common_bevy::summary::LOD_LEVELS;
use common_bevy::summary_mesh::MeshRegionKey;

/// The band cut for one LoD level: two circles on the ground, the inner
/// one shared with the finer level and the outer with the coarser, each
/// with its own centre since an edge follows the player only as fast as
/// both its levels are on screen (`EdgeCenters`). The shaders drop
/// fragments inside `inner` of `inner_center` or beyond `outer` of
/// `outer_center`, and morph the vertices across
/// `[outer - fade, outer - settle]` onto the coarser level's surface.
/// `settle` is one of the level's own cells: every triangle that reaches
/// the edge then lies wholly on the coarser surface, the two levels meet
/// parallel, and no sightline passes between them where they part. Field
/// order is the layout in `terrain_cut.wesl`. No name in an
/// imported shader module may end in a digit or start with an underscore:
/// the composer rejects any identifier naga's namer would rewrite.
#[derive(ShaderType, Debug, Clone, Copy, PartialEq)]
pub struct TerrainCut {
    pub inner_center: Vec2,
    pub outer_center: Vec2,
    pub inner: f32,
    pub outer: f32,
    pub fade: f32,
    pub settle: f32,
}

impl Default for TerrainCut {
    /// No cut: everything shows.
    fn default() -> Self {
        Self { inner_center: Vec2::ZERO, outer_center: Vec2::ZERO, inner: 0.0, outer: f32::MAX, fade: 0.0, settle: 0.0 }
    }
}

impl TerrainCut {
    /// The cut as the shaders see it: its centres taken off `origin`, the
    /// render origin's ground position.
    pub fn rendered(self, origin: Vec2) -> Self {
        Self { inner_center: self.inner_center - origin, outer_center: self.outer_center - origin, ..self }
    }
}

/// What of the ground's drawing changes as the player walks, as the
/// shaders read it (`shaders/terrain_cut.wesl`): the tile it is drawn about
/// and each level's cut, in the order of `LOD_LEVELS`.
#[derive(ShaderType, Debug, Clone, Copy, Default, PartialEq)]
pub struct Cuts {
    pub origin: TerrainOrigin,
    pub levels: [TerrainCut; LOD_LEVELS.len()],
}

impl Cuts {
    fn laid_out(&self) -> ShaderBuffer {
        let mut bytes = encase::StorageBuffer::new(Vec::<u8>::new());
        bytes.write(self).expect("plain numbers lay out");
        ShaderBuffer::from(bytes.into_inner())
    }
}

/// [`Cuts`] in the one buffer every ground and water material binds, and
/// as last written there. A material that held them would change with
/// every step, and a changed material has every mesh that wears it
/// measured, specialised and queued again. The buffer keeps its size, so
/// writing it changes no material.
#[derive(Resource)]
pub struct GroundCuts {
    told: Cuts,
    pub buffer: Handle<ShaderBuffer>,
}

impl FromWorld for GroundCuts {
    fn from_world(world: &mut World) -> Self {
        let told = Cuts::default();
        Self { told, buffer: world.resource_mut::<Assets<ShaderBuffer>>().add(told.laid_out()) }
    }
}

impl GroundCuts {
    pub fn tell(&mut self, cuts: Cuts, buffers: &mut Assets<ShaderBuffer>) {
        if self.told == cuts {
            return;
        }
        if let Some(mut buffer) = buffers.get_mut(&self.buffer) {
            *buffer = cuts.laid_out();
            self.told = cuts;
        }
    }
}

/// Where each band edge is drawn: the centre of the circle the finer
/// level's cut and the coarser level's arrival share, keyed by the finer
/// level. It follows the player only as fast as both levels are on screen
/// around where it would go, and eases when it moves, so a plate is not
/// cut before the plate replacing it is drawn; one left far behind, by a
/// teleport or a long wait for data, snaps to the player
/// (`world::update_terrain_cut`). The keep set holds both levels' regions
/// around a lagging centre.
#[derive(Resource, Default)]
pub struct EdgeCenters(pub HashMap<u32, Vec2>);

/// Where the tiles' models hand over to the far ground's cards, as the
/// shaders see it: the ring at the tiles' edge, its centre and radius, and
/// the width of the overlap inside it, at whose middle a tree's model
/// leaves and its card comes in. Rendered coordinates, as the regions'
/// transforms are; an unset ring shows the models and hides the cards.
#[derive(Resource, Clone, Copy, Default, PartialEq, bevy::render::extract_resource::ExtractResource)]
#[extract_app(bevy::render::RenderApp)]
pub struct CardBand {
    pub center: Vec2,
    pub inner: f32,
    pub overlap: f32,
}

/// The coarser level's surface at a terrain vertex: normal xyz, height w in
/// the mesh's frame. The vertex shaders morph position and normal onto it
/// across the transition strip.
pub const ATTRIBUTE_COARSE_SURFACE: MeshVertexAttribute =
    MeshVertexAttribute::new("Terrain_CoarseSurface", 0x7e88_a1c0, VertexFormat::Float32x4);

/// The tile the world is drawn about and a tile's radius, as the terrain
/// shader lays its lattices on the world's tiles: the origin's place on
/// each is whole steps, so a lattice keeps its draws through a rebase.
#[derive(Clone, Copy, Debug, PartialEq, ShaderType)]
pub struct TerrainOrigin {
    pub tile: IVec2,
    pub radius: f32,
}

impl TerrainOrigin {
    pub fn of(origin: &RenderOrigin) -> Self {
        Self { tile: IVec2::new(origin.tile().q, origin.tile().r), radius: common::grid::HEX_RADIUS }
    }
}

impl Default for TerrainOrigin {
    fn default() -> Self {
        Self::of(&RenderOrigin::default())
    }
}

/// Terrain material extension: the sand of the sea's floor and the grass on the
/// tops, stone on the faces, atmospheric fade from the view position,
/// and the band cut. The shaders are shared, and one material is made per
/// LoD level, which says whose cut it takes.
///
/// Every texture is sampled in world space, so its sampler must wrap: a
/// clamped sampler smears the edge texel across the terrain. Each asset is
/// a texture array of three seeds of the tile (texgen's `VARIANTS`), each
/// with its mip chain; the shader blends the layers by world position so
/// the repeat never lines up, and carries that count itself, since it
/// cannot read it from the asset.
#[derive(Asset, AsBindGroup, TypePath, Debug, Clone, Default)]
pub struct TerrainExtension {
    /// `assets/textures/grass-plain.dds`, on tile tops over world XZ.
    #[texture(101, dimension = "2d_array")]
    #[sampler(102)]
    pub grass: Handle<Image>,
    /// `assets/textures/cliff-stone.dds`, on faces over the vertical
    /// planes, world up as the tile's up.
    #[texture(103, dimension = "2d_array")]
    #[sampler(104)]
    pub cliff: Handle<Image>,
    /// The level's place in `LOD_LEVELS`: its cut in [`Cuts`], and the level
    /// of the land's horizons its ground reads (`shaders/horizon.wesl`).
    #[uniform(107)]
    pub rank: i32,
    /// [`GroundCuts::buffer`].
    #[storage(106, read_only)]
    pub cuts: Handle<ShaderBuffer>,
    /// The land's horizons (`plugins::horizon::HorizonCells`).
    #[texture(111, dimension = "2d_array", sample_type = "float", filterable = false)]
    pub horizon: Handle<Image>,
}

impl MaterialExtension for TerrainExtension {
    fn vertex_shader() -> ShaderRef {
        "shaders/terrain_vertex.wesl".into()
    }
    fn fragment_shader() -> ShaderRef {
        "shaders/terrain.wesl".into()
    }
    /// The depth prepass morphs and cuts too, so the depth the main pass
    /// tests against is the surface it draws.
    fn prepass_vertex_shader() -> ShaderRef {
        "shaders/terrain_prepass_vertex.wesl".into()
    }
    fn prepass_fragment_shader() -> ShaderRef {
        "shaders/terrain_prepass.wesl".into()
    }
    /// One vertex layout for every pass, the locations both vertex shaders
    /// declare: Bevy's own layouts differ between the main pass and the
    /// prepass and leave out the coarse surface.
    fn specialize(
        _pipeline: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        layout: &MeshVertexBufferLayoutRef,
        _key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        let attributes = [
            Mesh::ATTRIBUTE_POSITION.at_shader_location(0),
            Mesh::ATTRIBUTE_NORMAL.at_shader_location(1),
            Mesh::ATTRIBUTE_UV_0.at_shader_location(2),
            ATTRIBUTE_COARSE_SURFACE.at_shader_location(3),
        ];
        descriptor.vertex.buffers = vec![layout.0.get_layout(&attributes)?];
        Ok(())
    }
}

pub type TerrainMaterialAsset = ExtendedMaterial<StandardMaterial, TerrainExtension>;

#[derive(Debug, Default, Deref, DerefMut, Resource)]
pub struct EntityMap(BiMap<Entity,Entity>);

/// The map before any of the world has arrived.
pub fn world_map() -> common_bevy::resources::map::Map {
    common_bevy::resources::map::Map::new(qrz::Map::new(common::grid::HEX_RADIUS, common::grid::RISE))
}

#[derive(Debug, Resource)]
pub struct Server {
    /// Server's game world time when Init event was received
    pub server_time_at_init: u128,
    /// Client's elapsed time when Init event was received
    pub client_time_at_init: u128,
    /// Last time we sent a ping (for periodic pings)
    pub last_ping_time: u128,
    /// The trip to the server, half the round trip the transport measures
    pub latency: u128,
    /// How far past `latency` the clock leads, in milliseconds, held by how
    /// early the server says pings arrive ([`Server::arrived`])
    pub margin: f64,
    /// How early a ping arrives, and how far an arrival strays from that,
    /// both smoothed
    pub early: f64,
    pub spread: f64,
    /// The world's calendar, from `Init` and from every `Calendar` the
    /// server sends as an admin changes it: read through [`Server::wall`]
    /// by the date, the sky and the weather alone, never by timing. The
    /// client's own clock until `Init`, so the sky drawn while connecting
    /// is about now: the calendar cannot read a moment whose season began
    /// before the epoch.
    pub calendar: common_bevy::systems::Calendar,
}

impl Default for Server {
    fn default() -> Self {
        Self {
            server_time_at_init: 0,
            client_time_at_init: 0,
            last_ping_time: 0,
            latency: 50,
            margin: 40.0,
            early: 40.0,
            spread: 10.0,
            calendar: common_bevy::systems::Calendar::running(common_bevy::systems::wall_now()),
        }
    }
}

impl Server {
    /// Set the clock from `dt`, the server's game world time as it sent
    /// Init, received at `client_now`: the server has run on by the trip
    /// here since, and by nothing else, however long the client ran before.
    pub fn sync(&mut self, dt: Moment, client_now: u128) {
        self.server_time_at_init = dt.since(Moment::ZERO).as_millis().saturating_add(self.latency);
        self.client_time_at_init = client_now;
    }

    /// The calendar's moment at game time `game`: what the date, the sky
    /// and the weather read (`systems::Date`), held where the world's
    /// calendar is held. Billions of milliseconds, so never a float and
    /// never a timer's operand; the one place a moment is counted.
    pub fn wall(&self, game: Moment) -> u128 {
        self.calendar.at(game)
    }

    /// The game clock as this client lives it, at `client_now`: the
    /// server's, run on by the client's own elapsed time since it last
    /// sent it, and ahead of it by [`Server::lead`]. What the client does
    /// at a moment then reaches the server before the server's clock gets
    /// there: a press is judged at the moment it was made, a step taken out
    /// of a blow as it lands is taken by then, and no client's word is taken
    /// for a moment already past. A blow, which warns by most of a second,
    /// shows that much later. Every activation and recharge is counted on
    /// it.
    pub fn current_time(&self, client_now: u128) -> u128 {
        let time_since_init = client_now.saturating_sub(self.client_time_at_init);
        self.server_time_at_init.saturating_add(time_since_init).saturating_add(self.lead())
    }

    /// How far the clock leads the server's: a trip there, and the margin
    /// past it that arrivals hold ([`Server::arrived`]).
    pub fn lead(&self) -> u128 {
        (self.latency as f64 + self.margin).max(0.0) as u128
    }

    /// Takes an arrival: a ping reached the server `early` milliseconds
    /// before its moment, fewer than none where it came after. The margin
    /// moves a quarter of the way toward where arrivals stand four times
    /// their spread early, what a retransmission timer allows a trip
    /// (RFC 6298), so a press made on time is late only in a spike, and no
    /// less than a frame of the server's, which reads what came once in one.
    pub fn arrived(&mut self, early: i32) {
        let early = early as f64;
        self.spread = self.spread * 0.75 + (early - self.early).abs() * 0.25;
        self.early = self.early * 0.75 + early * 0.25;
        self.margin += ((4.0 * self.spread).clamp(20.0, 200.0) - early) / 4.0;
    }

    /// [`Server::current_time`] as a [`Moment`], the form activations and
    /// recharges are stamped in.
    pub fn now(&self, client_now: u128) -> Moment {
        Moment::from_millis(self.current_time(client_now) as u64)
    }
}

/// Terrain materials by LoD level, created on first use. Every level shares the textures,
/// loaded once here.
#[derive(Resource)]
pub struct TerrainMaterial {
    pub by_level: HashMap<u32, Handle<TerrainMaterialAsset>>,
    grass: Handle<Image>,
    cliff: Handle<Image>,
    horizon: Handle<Image>,
    cuts: Handle<ShaderBuffer>,
}

impl FromWorld for TerrainMaterial {
    fn from_world(world: &mut World) -> Self {
        let horizon = world.get_resource_or_init::<crate::plugins::horizon::HorizonCells>().0.clone();
        let cuts = world.get_resource_or_init::<GroundCuts>().buffer.clone();
        let assets = world.resource::<AssetServer>();
        let repeating = |path: &'static str| {
            assets
                .load_builder()
                .with_settings(|settings: &mut ImageLoaderSettings| {
                    // The asset declares its layers and mip chain; the sampler
                    // reads the chain, trilinear, so a tile far off is its own
                    // mean and not the texels the pixel happens to land on.
                    settings.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                        address_mode_u: ImageAddressMode::Repeat,
                        address_mode_v: ImageAddressMode::Repeat,
                        ..ImageSamplerDescriptor::linear()
                    });
                })
                .load(path)
        };
        Self {
            by_level: HashMap::new(),
            grass: repeating("textures/grass-plain.dds"),
            cliff: repeating("textures/cliff-stone.dds"),
            horizon,
            cuts,
        }
    }
}

impl TerrainMaterial {
    /// Level `r`'s material, made on first asking. `r` is one of `LOD_LEVELS`.
    pub fn for_level(&mut self, r: u32, materials: &mut Assets<TerrainMaterialAsset>) -> Handle<TerrainMaterialAsset> {
        self.by_level
            .entry(r)
            .or_insert_with(|| {
                materials.add(ExtendedMaterial {
                    base: StandardMaterial {
                        perceptual_roughness: 1.,
                        double_sided: true,
                        cull_mode: None,
                        // Mask is what gives the depth-only pipeline a fragment
                        // stage; base colour alpha is 1, so the cutoff itself
                        // never discards.
                        alpha_mode: AlphaMode::Mask(0.5),
                        ..default()
                    },
                    extension: TerrainExtension {
                        grass: self.grass.clone(),
                        cliff: self.cliff.clone(),
                        horizon: self.horizon.clone(),
                        rank: LOD_LEVELS.iter().position(|&level| level == r).expect("a level of the ladder") as i32,
                        cuts: self.cuts.clone(),
                    },
                })
            })
            .clone()
    }
}

/// Triangle statistics.
#[derive(Resource, Default)]
pub struct LodTriangleStats {
    /// Total triangles across all meshes.
    pub total_tris: u64,
    /// The mesh regions standing.
    pub mesh_count: u32,
    /// Per-band breakdown: r → (tris, mesh_count).
    pub per_band: std::collections::BTreeMap<u32, (u64, u32)>,
    /// Summary mesh tasks in flight.
    pub async_mesh: u32,
    /// The bytes of every mesh standing, as built.
    pub mesh_bytes: u64,
}

/// Tracks which chunks have been received on the client
#[derive(Debug, Default, Resource)]
pub struct LoadedChunks {
    pub chunks: HashSet<ChunkId>,
}

impl LoadedChunks {
    /// Mark a chunk as loaded
    pub fn insert(&mut self, chunk_id: ChunkId) {
        self.chunks.insert(chunk_id);
    }

    /// Remove evicted chunks from tracking
    pub fn evict(&mut self, chunk_ids: &[ChunkId]) {
        for chunk_id in chunk_ids {
            self.chunks.remove(chunk_id);
        }
    }
}

/// Per-mesh-region state for summary rendering.
pub struct SummaryMeshState {
    pub task: Option<bevy::tasks::Task<SummaryMeshBuildResult>>,
    pub entity: Option<Entity>,
    pub mesh_handle: Option<Handle<Mesh>>,
    pub tri_count: u32,
    /// The mesh's bytes as built: its vertices' attributes and its indices.
    pub bytes: usize,
    /// When the region's first build was dispatched: how long it took to
    /// stand on screen is counted from here.
    pub asked: std::time::Instant,
    /// The region's cover, placed with the ground and spawned as children
    /// of its entity once the cover kit has loaded.
    pub cover: Vec<crate::plugins::cover::CoverInstance>,
    /// Whether the entity now standing carries its cover as models: set as
    /// they are spawned within the models' reach, cleared as they are taken
    /// down beyond it and whenever the entity or its children go.
    pub models_spawned: bool,
    /// The last build yielded nothing — a cell or ring cell had no data
    /// yet. Retried once data has arrived since `epoch`, not on every run:
    /// retrying every frame would take the build slots from regions that
    /// can be built.
    pub waiting: bool,
    /// Whether every chunk under the region had been streamed when its
    /// last build was dispatched. A region's ground can be built from the
    /// summaries the server sends, which reach past the tiles, while the
    /// covers its trees come from have not arrived; such a region is
    /// built once more when they all have.
    pub tiles_loaded: bool,
    /// Whether a tile under the region changed since its last build, so
    /// its trees stand as they were: built once more.
    pub stale: bool,
    /// `SummaryMeshes::epoch` when the last build was dispatched. Data that
    /// lands while a build is in flight, or on a run whose task budget was
    /// spent before this region's turn, is data the region has not built
    /// from, and that run's own change flag is gone by the time it could.
    pub epoch: u64,
}

impl SummaryMeshState {
    /// Whether a build may be dispatched at data `epoch` with the region's
    /// tiles `tiles_loaded`: none in flight, and either nothing built and
    /// not still waiting on the data it last built from, or built without
    /// the tiles its trees come from and holding them now.
    pub fn wants_build(&self, epoch: u64, tiles_loaded: bool) -> bool {
        if self.task.is_some() {
            return false;
        }
        if self.entity.is_none() {
            return !(self.waiting && self.epoch == epoch);
        }
        self.stale || tiles_loaded && !self.tiles_loaded
    }
}

/// Raw geometry of the water over a mesh region; empty where none stands.
#[derive(Clone, Default)]
pub struct WaterGeometry {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// How each vertex stands by a fall
    /// (`common_bevy::summary_mesh::SummaryMeshResult::falls`).
    pub falls: Vec<[f32; 2]>,
    /// The way the water runs at each vertex
    /// (`common_bevy::summary_mesh::SummaryMeshResult::courses`).
    pub courses: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    /// The triangles that are falls' faces, over the same vertices.
    pub fall_indices: Vec<u32>,
}

/// Result from an async summary mesh build task: raw geometry, turned into
/// a Mesh on the main thread.
pub struct SummaryMeshBuildResult {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// What the ground carries in its texture coordinates' place
    /// (`summary_mesh::SummaryMeshResult::ground_uv`).
    pub uv: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    pub tri_count: u32,
    pub water: WaterGeometry,
    pub cover: Vec<crate::plugins::cover::CoverInstance>,
}

/// Tracks mesh state for all summary mesh regions.
#[derive(Resource, Default)]
pub struct SummaryMeshes {
    pub states: HashMap<MeshRegionKey, SummaryMeshState>,
    /// Counts the dispatch runs that found new map or summary data. A
    /// waiting region is retried while its build's epoch is behind it.
    pub epoch: u64,
    /// Regions owed a build that the last dispatch run left for a later
    /// frame, its task budget spent.
    pub queued: usize,
}

impl SummaryMeshes {
    /// Takes down a region's mesh where one stands, and forgets its state.
    pub fn drop_region(&mut self, key: &MeshRegionKey, commands: &mut Commands) {
        if let Some(state) = self.states.remove(key) {
            if let Some(entity) = state.entity {
                commands.entity(entity).despawn();
            }
        }
    }
}

/// Marker component for summary mesh entities.
#[derive(Component)]
pub struct SummaryMesh;

/// Marker component for the water mesh under a summary mesh entity.
#[derive(Component)]
pub struct WaterMesh;

/// The client's metrics (`common::metrics::client`), recorded by any
/// system: `metrics.record(&m::X, value)`, `metrics.time(&m::X)`. The
/// recorder keeps what it is given until it publishes, and only admin
/// builds publish (`plugins::diagnostics::publish`), so elsewhere this
/// records nothing. Shared, because a frame is main-thread work and
/// render-thread work and the render app holds a clone of the same
/// recorder.
#[derive(Resource, Clone)]
pub struct Metrics {
    #[cfg(feature = "admin")]
    recorder: Arc<common::metrics::Recorder>,
}

impl Default for Metrics {
    fn default() -> Self {
        Self {
            #[cfg(feature = "admin")]
            recorder: {
                let group = common::metrics::CLIENT_GROUP;
                let publisher = common::metrics::publisher(group).inspect_err(|e| warn!("metrics: no publisher on {group}: {e}")).ok();
                Arc::new(common::metrics::Recorder::new(publisher))
            },
        }
    }
}

#[cfg_attr(not(feature = "admin"), allow(unused_variables))]
impl Metrics {
    /// Times `timer` until the guard drops.
    pub fn time(&self, timer: &'static common::metrics::Metric) -> Option<common::metrics::Scope<'_>> {
        #[cfg(feature = "admin")]
        return Some(self.recorder.time(timer));
        #[cfg(not(feature = "admin"))]
        None
    }

    pub fn record(&self, metric: &'static common::metrics::Metric, value: impl Into<f64>) {
        #[cfg(feature = "admin")]
        self.recorder.record(metric, value);
    }

    /// Records `label`'s of a family.
    pub fn record_in(&self, family: &'static common::metrics::Family, label: &str, value: impl Into<f64>) {
        #[cfg(feature = "admin")]
        self.recorder.record_in(family, label, value);
    }

    /// Publishes everything recorded, stamped `now` of the client's clock.
    #[cfg(feature = "admin")]
    pub fn publish(&self, now: f64) {
        self.recorder.publish(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_does_not_run_ahead_by_the_clients_uptime() {
        let at = |uptime: u128| {
            let mut server = Server::default();
            server.sync(Moment::from_millis(10_000), uptime);
            server.current_time(uptime + 1_500)
        };
        assert_eq!(at(0), at(90_000), "time on the character screen shifts nothing");
    }

    #[test]
    fn the_clock_starts_a_trip_past_what_the_server_sent_and_leads_it() {
        let mut server = Server::default();
        server.sync(Moment::from_millis(10_000), 4_000);
        assert_eq!(server.current_time(4_000), 10_000 + server.latency + server.lead());
    }

    /// Pings over a link whose trips run through `trips` in turn, the
    /// transport's measure of it `latency`: how early each of the last round
    /// came, and the lead they came to.
    fn pings(latency: u128, trips: &[i32]) -> (Vec<i32>, u128) {
        let mut server = Server { latency, ..Server::default() };
        let mut last = Vec::new();
        for _ in 0..100 {
            last = trips.iter().map(|trip| {
                let early = server.lead() as i32 - trip;
                server.arrived(early);
                early
            }).collect();
        }
        (last, server.lead())
    }

    #[test]
    fn the_lead_brings_what_is_done_at_a_moment_there_before_it() {
        let (steady, near) = pings(50, &[60, 62, 58, 60]);
        let (jittery, far) = pings(50, &[20, 100, 40, 80]);
        assert!(steady.iter().chain(&jittery).all(|&early| early > 0), "{steady:?} {jittery:?}");
        assert!(far > near, "a link that strays leads further");
        let (_, misjudged) = pings(10, &[60, 62, 58, 60]);
        assert!(misjudged.abs_diff(near) <= 2, "a trip the transport misjudges is made up: {misjudged} {near}");
    }

    #[test]
    fn a_pong_takes_back_the_time_the_server_lost() {
        let mut server = Server::default();
        server.sync(Moment::from_millis(10_000), 0);
        // The server stalls and its clock falls 1_750 behind the client's
        server.sync(Moment::from_millis(10_000 + 20_000 - 1_750), 20_000);
        assert_eq!(server.current_time(20_000), 10_000 + 20_000 - 1_750 + server.latency + server.lead());
    }
}
