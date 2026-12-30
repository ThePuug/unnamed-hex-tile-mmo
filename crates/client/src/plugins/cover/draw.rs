//! The instanced draw of the cover: every tree, stump, bush, boulder or
//! pile of one model, whichever region it stands in, as one stand, drawn with one call per pass, near
//! as the model and far, past the ring, as its kind's card.
//!
//! The world arrives in regions and the draw does not follow it: a region
//! only says what it stands, as its [`RegionCover`]. All that stands is in
//! one instance buffer, a region's instances one run of it, written as the
//! region comes or changes and let go of as it goes, and a stand is the
//! parts of those runs that are of its model. Each instance carries its
//! region's slot in the cover's table of frames, so the instances stay in
//! their regions' frames and the render origin moves them all without an
//! instance being rewritten.
//!
//! A region's instances of a model lie patch by patch ([`Patch`]): those
//! that stand near each other, with a box of their own. Every frame each
//! view keeps the patches it can see, as the arguments of one indirect draw
//! each, and a stand is one multi-draw of them, less what the GPU finds
//! hidden (`cull`): the CPU records a call a stand rather than a call a
//! patch and model.
//! Models cast into the sun's shadow maps from the same buffer (`shadow`).
//! Models and cards are opaque, and go into the depth prepass and then the
//! opaque pass: the prepass writes every silhouette,
//! so the opaque pass shades each pixel of the cover once and never shades
//! the ground a canopy covers. A card is a quad the shader turns to the
//! camera, with the model's baked picture on it.

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;
use std::sync::Arc;

use bevy::asset::UntypedAssetId;
use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::{self, NoFrustumCulling, VisibilityClass};
use bevy::core_pipeline::core_3d::{Opaque3d, Opaque3dBatchSetKey, Opaque3dBinKey};
use bevy::core_pipeline::prepass::{Opaque3dPrepass, OpaqueNoLightmap3dBatchSetKey, OpaqueNoLightmap3dBinKey};
use bevy::ecs::query::QueryItem;
use bevy::ecs::system::{lifetimeless::*, SystemParamItem};
use bevy::math::Vec3A;
use bevy::mesh::{MeshVertexBufferLayoutRef, VertexBufferLayout};
use bevy::pbr::{LightEntity, MeshPipeline, MeshPipelineKey, MeshPipelineSystems, RenderMeshInstances, SetMeshViewBindGroup, SetMeshViewBindingArrayBindGroup, ViewKeyCache, MATERIAL_BIND_GROUP_INDEX};
use bevy::prelude::*;
use bevy::shader::ShaderDefVal;
use bevy::render::extract_component::{ExtractComponent, ExtractComponentPlugin};
use bevy::render::extract_resource::ExtractResourcePlugin;
use bevy::render::mesh::{
    allocator::{MeshAllocator, MeshSlabs},
    RenderMesh, RenderMeshBufferInfo,
};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_phase::{
    AddRenderCommand, BinnedPhaseItem, BinnedRenderPhaseType, DrawFunctionId, DrawFunctions, PhaseItem, RenderCommand,
    RenderCommandResult, SetItemPipeline, TrackedRenderPass, ViewBinnedRenderPhases,
};
use bevy::render::render_resource::binding_types::{sampler, storage_buffer_read_only, texture_2d_array, uniform_buffer};
use crate::plugins::horizon::HorizonCells;
use bevy::render::render_resource::*;
use bevy::render::renderer::{RenderDevice, RenderQueue};
use bevy::render::sync_component::SyncComponent;
use bevy::render::sync_world::MainEntity;
use bevy::render::texture::GpuImage;
use bevy::render::view::{ExtractedView, RenderVisibleEntities, RetainedViewEntity};
use bevy::render::{Extract, ExtractSchedule, MainWorld, Render, RenderApp, RenderStartup, RenderSystems};
use bytemuck::{Pod, Zeroable};
use super::cull::{Culling, DrawBox, Sight};
use super::{Kind, Marked};

use crate::resources::CardBand;
use crate::systems::camera::NEAR_FADE_RADIUS;

const MODEL_SHADER: &str = "shaders/models.wesl";
const CARD_SHADER: &str = "shaders/cards.wesl";

/// The fragment stage each shader writes its silhouette into the depth
/// prepass with: the colour stage's discards and nothing else.
const DEPTH_ENTRY: &str = "prepass_fragment";

/// The fragment stage each shader shades with. Both stages live in one
/// module, so neither is the module's only one and each pipeline must
/// name the one it wants.
const COLOUR_ENTRY: &str = "fragment";

/// One instance as the shader reads it: its place in its region's frame and
/// its scale, then the cosine and sine of its turn; for a card, the first
/// of its layers in the card texture, its mirror, one or minus one, and the
/// model's height in world units; for a model, one where it stands past
/// the ring and not inside it. The last component of the second is the
/// slot of its region's frame, given as the region is stood. The third is the
/// quaternion that tips a model, once turned, onto the ground, then how far
/// the rock over it shuts out the sky, and last what its biome makes of its
/// colours ([`super::Kind::tint`]).
#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct Instance {
    pub pos_scale: [f32; 4],
    pub turn: [f32; 4],
    pub tilt: [f32; 4],
    pub shut: f32,
    pub tint: f32,
}

impl Instance {
    pub fn model(translation: Vec3, yaw: f32, tilt: Quat, scale: f32) -> Self {
        Instance {
            pos_scale: [translation.x, translation.y, translation.z, scale],
            turn: [yaw.cos(), yaw.sin(), 0.0, 0.0],
            tilt: tilt.to_array(),
            shut: 0.0,
            tint: 0.0,
        }
    }

    /// This one under rock that shuts out the sky by `shut`, none to whole.
    pub fn under_rock(self, shut: f32) -> Self {
        Instance { shut, ..self }
    }

    /// This one in its biome's colours ([`super::Kind::tint`]).
    pub fn tinted(self, tint: f32) -> Self {
        Instance { tint, ..self }
    }

    /// This one in its region's frame, the one at `slot` of the table.
    fn in_slot(mut self, slot: u32) -> Self {
        self.turn[3] = slot as f32;
        self
    }

    /// This model, drawn past the ring, where cards are, and not inside it.
    pub fn far(mut self) -> Self {
        self.turn[2] = 1.0;
        self
    }

    /// Where the point `local` of a model, in the model's own frame, stands
    /// in its region's: the instance's own placing, as `shaders/models.wesl`
    /// does it.
    pub fn place(&self, local: Vec3) -> Vec3 {
        let [x, y, z, scale] = self.pos_scale;
        let [cos, sin, ..] = self.turn;
        let p = local * scale;
        let turned = Vec3::new(p.x * cos - p.z * sin, p.y, p.x * sin + p.z * cos);
        Quat::from_array(self.tilt) * turned + Vec3::new(x, y, z)
    }

    /// A card: the first layer of its variation's pictures, mirrored by
    /// its turn, facing left or right of the front, and `height` tall as
    /// scaled, which the shader centres the picture on.
    pub fn card(translation: Vec3, yaw: f32, scale: f32, layer: u32, height: f32) -> Self {
        let mirror = if yaw.sin() < 0.0 { -1.0 } else { 1.0 };
        Instance {
            pos_scale: [translation.x, translation.y, translation.z, scale],
            turn: [layer as f32, mirror, height, 0.0],
            tilt: Quat::IDENTITY.to_array(),
            shut: 0.0,
            tint: 0.0,
        }
    }
}

/// Which stand an instance is drawn in: one variation's model, or one kind's
/// cards on one island, whose variations differ only by the layers their
/// instances name. An island stands thousands and changes them alone, so
/// its cards are gathered with no other's.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum StandKey {
    Model(Kind, usize),
    Cards(AssetId<Image>, world::CellId),
}

/// One thing on its way into a part: its instance, how far any of it
/// stands up or out from its foot, whether it hangs down from there and not
/// up, and the patch it goes in.
pub struct Placed {
    pub instance: Instance,
    pub reach: f32,
    pub hangs: bool,
    pub patch: (i32, i32),
}

/// So many of a part's instances, one after another, that stand near each
/// other, and the box they stand in, in the region's frame: the least that
/// is drawn or not.
#[derive(Clone, Copy, Debug)]
pub struct Patch {
    pub bounds: Aabb,
    pub count: u32,
}

/// One stand's share of a region: the mesh the stand draws, the kind's
/// cards where it is a stand of cards, and the region's instances in it,
/// patch by patch.
pub struct CoverPart {
    pub key: StandKey,
    pub mesh: Handle<Mesh>,
    pub cards: Option<Arc<Cards>>,
    pub instances: Vec<Instance>,
    pub patches: Arc<[Patch]>,
}

impl CoverPart {
    pub fn new(key: StandKey, mesh: Handle<Mesh>, cards: Option<Arc<Cards>>, mut placed: Vec<Placed>) -> Self {
        placed.sort_by_key(|p| p.patch);
        let patches = placed.chunk_by(|a, b| a.patch == b.patch).map(|run| Patch { bounds: boxed(run), count: run.len() as u32 }).collect();
        CoverPart { key, mesh, cards, instances: placed.into_iter().map(|p| p.instance).collect(), patches }
    }
}

/// The box `placed` stand in, from each one's foot up, or down where it
/// hangs, and about it.
fn boxed(placed: &[Placed]) -> Aabb {
    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for Placed { instance, reach, hangs, .. } in placed {
        let [x, y, z, _] = instance.pos_scale;
        let (down, up) = if *hangs { (*reach, 0.0) } else { (0.0, *reach) };
        lo = lo.min(Vec3::new(x - reach, y - down, z - reach));
        hi = hi.max(Vec3::new(x + reach, y + up, z + reach));
    }
    Aabb::from_min_max(lo, hi)
}

/// What a region stands, by stand, and the box they stand in, in the
/// region's frame. The region's own entity carries it, so the region
/// going takes its instances out of their stands with it.
#[derive(Component)]
pub struct RegionCover {
    pub parts: Vec<CoverPart>,
    pub bounds: Aabb,
}

impl RegionCover {
    /// The cover of `parts`, boxed about every patch.
    pub fn new(parts: Vec<CoverPart>) -> Self {
        let (mut lo, mut hi) = (Vec3A::splat(f32::MAX), Vec3A::splat(f32::MIN));
        for patch in parts.iter().flat_map(|p| p.patches.iter()) {
            lo = lo.min(patch.bounds.min());
            hi = hi.max(patch.bounds.max());
        }
        RegionCover { parts, bounds: Aabb::from_min_max(lo.into(), hi.into()) }
    }

    /// This cover in several that together stand the same, each of whole
    /// patches and no more than `most` instances, but where one patch is.
    pub fn cut(self, most: usize) -> Vec<RegionCover> {
        let (mut covers, mut parts, mut held) = (Vec::new(), Vec::new(), 0);
        for CoverPart { key, mesh, cards, mut instances, patches } in self.parts {
            let mut patches = &patches[..];
            while !patches.is_empty() {
                let mut count = 0;
                let fit = patches.iter().take_while(|patch| {
                    count += patch.count as usize;
                    held + count <= most
                });
                let fit = match fit.count() {
                    0 if held > 0 => {
                        covers.push(RegionCover::new(std::mem::take(&mut parts)));
                        held = 0;
                        continue;
                    }
                    fit => fit.max(1),
                };
                let (these, rest) = patches.split_at(fit);
                let count = these.iter().map(|patch| patch.count as usize).sum();
                let left = instances.split_off(count);
                parts.push(CoverPart { key, mesh: mesh.clone(), cards: cards.clone(), instances: std::mem::replace(&mut instances, left), patches: these.into() });
                (patches, held) = (rest, held + count);
            }
        }
        if !parts.is_empty() {
            covers.push(RegionCover::new(parts));
        }
        covers
    }
}

/// What one region stands in a stand: its run of the instance buffer, and
/// the patches it lies in, one after another.
#[derive(Clone)]
struct StandRange {
    slot: u32,
    start: u32,
    count: u32,
    patches: Arc<[Patch]>,
}

/// What a stand draws of the instance buffer: each region's run.
#[derive(Clone, Default)]
pub struct StandDraw(Arc<Vec<StandRange>>);

/// A stand of models. The entity holds the model's mesh and no material,
/// so nothing else draws it, and is never culled whole: its regions are.
#[derive(Component, Clone, Default)]
#[require(VisibilityClass, NoFrustumCulling)]
#[component(on_add = visibility::add_visibility_class::<ModelStand>)]
pub struct ModelStand(pub StandDraw);

/// A stand of one kind's cards. The entity holds the shared quad.
#[derive(Component, Clone)]
#[require(VisibilityClass, NoFrustumCulling)]
#[component(on_add = visibility::add_visibility_class::<CardStand>)]
pub struct CardStand {
    pub draw: StandDraw,
    pub cards: Arc<Cards>,
}

/// A stand the draw takes its instances from.
pub trait Stand: Component {
    /// What the overlay calls the time spent queueing stands of this kind
    /// into the opaque pass, and into the depth prepass before it.
    const TIMER: &'static common::metrics::Metric;
    const DEPTH_TIMER: &'static common::metrics::Metric;

    /// What the metrics call the instances of this kind a frame draws, and
    /// the draws they come in.
    const DRAWN: &'static common::metrics::Metric;
    const DRAWS: &'static common::metrics::Metric;

    fn draw(&self) -> &StandDraw;
}

impl Stand for ModelStand {
    const TIMER: &'static common::metrics::Metric = &common::metrics::client::MODEL_Q;
    const DEPTH_TIMER: &'static common::metrics::Metric = &common::metrics::client::MODEL_Z;
    const DRAWN: &'static common::metrics::Metric = &common::metrics::client::MODELS;
    const DRAWS: &'static common::metrics::Metric = &common::metrics::client::MODEL_DRAWS;

    fn draw(&self) -> &StandDraw { &self.0 }
}

impl Stand for CardStand {
    const TIMER: &'static common::metrics::Metric = &common::metrics::client::CARD_Q;
    const DEPTH_TIMER: &'static common::metrics::Metric = &common::metrics::client::CARD_Z;
    const DRAWN: &'static common::metrics::Metric = &common::metrics::client::CARDS;
    const DRAWS: &'static common::metrics::Metric = &common::metrics::client::CARD_DRAWS;

    fn draw(&self) -> &StandDraw { &self.draw }
}

/// One view of a kind's card, as the model declared it: the frame in
/// world units and the elevation it was baked from, in radians.
#[derive(Clone, Copy, Debug)]
pub struct CardView {
    pub width: f32,
    pub height: f32,
    pub elevation: f32,
}

/// The layers of one variation's pictures in a card texture: each view's
/// unlit colour then its shape, side then top, as modelgen packs them.
pub const CARD_LAYERS: u32 = 4;

/// A kind's cards: the texture array, `CARD_LAYERS` per variation, and
/// the two views' frames.
#[derive(Debug)]
pub struct Cards {
    pub texture: Handle<Image>,
    pub side: CardView,
    pub top: CardView,
}

impl SyncComponent<RenderApp> for ModelStand {
    type Target = ModelStand;
}

impl ExtractComponent<RenderApp> for ModelStand {
    type QueryData = &'static ModelStand;
    type QueryFilter = ();
    type Out = ModelStand;

    fn extract_component(stand: QueryItem<'_, '_, Self::QueryData>) -> Option<Self::Out> {
        Some(stand.clone())
    }
}

impl SyncComponent<RenderApp> for CardStand {
    type Target = CardStand;
}

impl ExtractComponent<RenderApp> for CardStand {
    type QueryData = &'static CardStand;
    type QueryFilter = ();
    type Out = CardStand;

    fn extract_component(stand: QueryItem<'_, '_, Self::QueryData>) -> Option<Self::Out> {
        Some(stand.clone())
    }
}

/// Every stand and every region standing cover: each region's slot in the
/// table of frames, its run of the instance buffer, its box, and the stands
/// it has instances in; and each stand's entity and runs.
#[derive(Resource, Default)]
pub struct Stands {
    stands: HashMap<StandKey, StandEntry>,
    regions: HashMap<Entity, RegionEntry>,
    free: Vec<u32>,
    slots: u32,
    runs: Runs,
}

/// A stand: its entity, once spawned, the runs it draws, and whether they
/// are other than the entity has.
struct StandEntry {
    entity: Option<Entity>,
    draw: StandDraw,
    stale: bool,
    mesh: Handle<Mesh>,
    cards: Option<Arc<Cards>>,
}

struct RegionEntry {
    slot: u32,
    run: Range<u32>,
    bounds: Aabb,
    keys: Vec<StandKey>,
}

impl Stands {
    /// Each region standing cover: its entity, its slot, and its box in
    /// its own frame.
    fn regions(&self) -> impl Iterator<Item = (Entity, u32, &Aabb)> {
        self.regions.iter().map(|(&e, r)| (e, r.slot, &r.bounds))
    }

    fn take_slot(&mut self) -> u32 {
        self.free.pop().unwrap_or_else(|| {
            self.slots += 1;
            self.slots - 1
        })
    }

    /// Takes what a region stood out of its stands, and gives its slot and
    /// its run back.
    fn let_go(&mut self, region: Entity) {
        let Some(RegionEntry { slot, run, keys, .. }) = self.regions.remove(&region) else { return };
        for key in keys {
            let Some(stand) = self.stands.get_mut(&key) else { continue };
            Arc::make_mut(&mut stand.draw.0).retain(|range| range.slot != slot);
            stand.stale = true;
        }
        self.free.push(slot);
        self.runs.give(run);
    }

    /// Stands what `cover` says of a region in its stands: the region's
    /// instances as they are to be written, each with its slot, from where
    /// they start.
    fn stand(&mut self, region: Entity, cover: &RegionCover) -> (u32, Vec<Instance>) {
        let slot = self.take_slot();
        let run = self.runs.take(cover.parts.iter().map(|part| part.instances.len() as u32).sum());
        let mut start = run.start;
        for part in &cover.parts {
            let stand = self.stands.entry(part.key).or_insert_with(|| StandEntry { entity: None, draw: default(), stale: true, mesh: part.mesh.clone(), cards: part.cards.clone() });
            let count = part.instances.len() as u32;
            Arc::make_mut(&mut stand.draw.0).push(StandRange { slot, start, count, patches: part.patches.clone() });
            stand.stale = true;
            start += count;
        }
        let instances = cover.parts.iter().flat_map(|part| &part.instances).map(|&instance| instance.in_slot(slot)).collect();
        let written = (run.start, instances);
        self.regions.insert(region, RegionEntry { slot, run, bounds: cover.bounds, keys: cover.parts.iter().map(|part| part.key).collect() });
        written
    }
}

/// Runs of one buffer, taken and given back: the free ones between those
/// taken, by where each starts, no two beside each other, and where the
/// last one taken ends.
#[derive(Default)]
struct Runs {
    free: BTreeMap<u32, u32>,
    end: u32,
}

impl Runs {
    /// A run of `count` that no other taken shares: the first free one that
    /// holds it, or past them all.
    fn take(&mut self, count: u32) -> Range<u32> {
        let Some((&start, &free)) = self.free.iter().find(|(_, free)| **free >= count) else {
            self.end += count;
            return self.end - count..self.end;
        };
        self.free.remove(&start);
        if free > count {
            self.free.insert(start + count, free - count);
        }
        start..start + count
    }

    fn give(&mut self, run: Range<u32>) {
        if run.is_empty() {
            return;
        }
        let (mut start, mut end) = (run.start, run.end);
        if let Some((&before, _)) = self.free.range(..start).next_back().filter(|(&before, &count)| before + count == start) {
            self.free.remove(&before);
            start = before;
        }
        if let Some(count) = self.free.remove(&end) {
            end += count;
        }
        if end == self.end {
            self.end = start;
        } else {
            self.free.insert(start, end - start);
        }
    }
}

/// Instances on their way into the buffer, each run from where it starts,
/// in the order they are to be written. They go with the frame that draws
/// them, in the render world: written as a region changes, a run given back
/// and taken again would be drawn by the frame before as what it now holds.
#[derive(Resource, Default)]
pub struct Written(Vec<(u32, Vec<Instance>)>);

/// Follow the regions' cover into the stands: a region that comes takes a
/// slot and a run of the instance buffer, one that changes takes them anew,
/// and one that goes gives them back. A stand is spawned the first time a
/// region stands its model and kept after, empty or not; an island's cards
/// go with the island.
#[allow(clippy::too_many_arguments)]
pub fn update_stands(
    mut commands: Commands,
    mut stands: ResMut<Stands>,
    mut written: ResMut<Written>,
    regions: Query<Entity, With<RegionCover>>,
    changed: Query<(Entity, &RegionCover), Changed<RegionCover>>,
    mut gone: RemovedComponents<RegionCover>,
    mut model_stands: Query<&mut ModelStand>,
    mut card_stands: Query<&mut CardStand>,
    timers: Res<crate::resources::Metrics>,
) {
    let _t = timers.time(&common::metrics::client::STANDS);
    for entity in gone.read() {
        if !regions.contains(entity) {
            stands.let_go(entity);
        }
    }
    for (entity, cover) in &changed {
        stands.let_go(entity);
        written.0.push(stands.stand(entity, cover));
    }
    stands.stands.retain(|_, stand| {
        if !std::mem::take(&mut stand.stale) {
            return true;
        }
        let draw = stand.draw.clone();
        match (stand.entity, &stand.cards) {
            (Some(entity), Some(_)) if draw.0.is_empty() => {
                commands.entity(entity).despawn();
                return false;
            }
            (Some(entity), _) => {
                if let Ok(mut stand) = card_stands.get_mut(entity) {
                    stand.draw = draw;
                } else if let Ok(mut stand) = model_stands.get_mut(entity) {
                    stand.0 = draw;
                }
            }
            (None, cards) => {
                let mut spawned = commands.spawn((Mesh3d(stand.mesh.clone()), Transform::IDENTITY));
                match cards {
                    Some(cards) => spawned.insert(CardStand { draw, cards: cards.clone() }),
                    None => spawned.insert(ModelStand(draw)),
                };
                stand.entity = Some(spawned.id());
            }
        }
        true
    });
}

/// The one buffer of every instance standing, as long as the furthest run
/// yet written to it and more.
#[derive(Resource, Default)]
pub struct Instances(Option<Buffer>);

fn extract_written(mut main: ResMut<MainWorld>, mut written: ResMut<Written>) {
    written.0.append(&mut main.resource_mut::<Written>().0);
}

/// Writes each run where it lies. A buffer too short for one is replaced by
/// one twice as long, which takes over what it held.
fn write_instances(mut instances: ResMut<Instances>, mut written: ResMut<Written>, render_device: Res<RenderDevice>, render_queue: Res<RenderQueue>) {
    const EACH: u64 = size_of::<Instance>() as u64;
    let Some(end) = written.0.iter().map(|(start, run)| (*start as u64 + run.len() as u64) * EACH).max() else { return };
    if instances.0.as_ref().is_none_or(|held| held.size() < end) {
        let longer = render_device.create_buffer(&BufferDescriptor {
            label: Some("cover_instances"),
            size: end.next_power_of_two(),
            usage: BufferUsages::VERTEX | BufferUsages::COPY_SRC | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        if let Some(held) = &instances.0 {
            let mut encoder = render_device.create_command_encoder(&CommandEncoderDescriptor { label: Some("cover_instances") });
            encoder.copy_buffer_to_buffer(held, 0, &longer, 0, held.size());
            render_queue.submit([encoder.finish()]);
        }
        instances.0 = Some(longer);
    }
    let Some(buffer) = &instances.0 else { return };
    for (start, run) in written.0.drain(..) {
        render_queue.write_buffer(buffer, start as u64 * EACH, bytemuck::cast_slice(&run));
    }
}

pub struct CoverDrawPlugin;

impl Plugin for CoverDrawPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Stands>().init_resource::<Written>();
        app.add_plugins((
            ExtractComponentPlugin::<ModelStand>::default(),
            ExtractComponentPlugin::<CardStand>::default(),
            ExtractResourcePlugin::<CardBand>::default(),
            ExtractResourcePlugin::<Marked>::default(),
        ));
        crate::plugins::shell::Stays::of_the_character(app, Marked::default);
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else { return };
        render_app
            .init_resource::<SpecializedMeshPipelines<ModelPipeline>>()
            .init_resource::<SpecializedMeshPipelines<CardPipeline>>()
            .init_resource::<RegionTable>()
            .init_resource::<CoverBuffers>()
            .init_resource::<StandDraws>()
            .init_resource::<Written>()
            .init_resource::<Instances>()
            .add_render_command::<Opaque3d, DrawModels>()
            .add_render_command::<Opaque3d, DrawCards>()
            .add_render_command::<Opaque3dPrepass, DrawModels>()
            .add_render_command::<Opaque3dPrepass, DrawCards>()
            // `MeshPipeline` is built in `RenderStartup` as well, and this
            // clones it.
            .add_systems(RenderStartup, init_pipelines.after(MeshPipelineSystems))
            .add_systems(ExtractSchedule, (extract_region_table, extract_written))
            .add_systems(
                Render,
                (
                    queue_stands::<ModelStand, ModelPipeline, DrawModels, Opaque3dPrepass>.in_set(RenderSystems::Queue),
                    queue_stands::<ModelStand, ModelPipeline, DrawModels, Opaque3d>.in_set(RenderSystems::Queue),
                    queue_stands::<CardStand, CardPipeline, DrawCards, Opaque3dPrepass>.in_set(RenderSystems::Queue),
                    queue_stands::<CardStand, CardPipeline, DrawCards, Opaque3d>.in_set(RenderSystems::Queue),
                    (prepare_cover_buffers, prepare_stand_draws, write_instances).in_set(RenderSystems::PrepareResources),
                    prepare_cover_bind_groups.in_set(RenderSystems::PrepareBindGroups),
                ),
            );
    }
}

/// What every drawing of the cover reads alike: the ring where the models
/// hand over to the cards — its centre, radius and overlap — the foot of
/// what G will act on with w 1 while there is one, and the radius about the
/// camera inside which everything fades.
#[derive(Clone, Copy, Default, ShaderType)]
struct CoverUniform {
    band: Vec4,
    marked: Vec4,
    near_fade: f32,
}

/// A kind's two card frames as the shader's uniform: width, height and
/// elevation of the side, then the top.
#[derive(Clone, Copy, ShaderType)]
struct CardUniform {
    side: Vec4,
    top: Vec4,
}

impl CardUniform {
    fn of(cards: &Cards) -> Self {
        let v = |c: CardView| Vec4::new(c.width, c.height, c.elevation, 0.0);
        CardUniform { side: v(cards.side), top: v(cards.top) }
    }
}

/// Which pipeline a batch is drawn with: the view's own key, and whether
/// this is the depth prepass's drawing of it.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct BatchKey {
    view: MeshPipelineKey,
    depth_only: bool,
}

/// The standard lighting the cover is lit by declares the material's group,
/// which a stand never binds: unread, it needs only its index.
pub fn material_group() -> ShaderDefVal {
    ShaderDefVal::UInt("MATERIAL_BIND_GROUP".into(), MATERIAL_BIND_GROUP_INDEX as u32)
}

/// The instance buffer as every stage that stands the cover reads it.
pub fn instance_layout() -> VertexBufferLayout {
    use std::mem::offset_of;
    let of = |shader_location: u32, offset: usize, format: VertexFormat| VertexAttribute { format, offset: offset as u64, shader_location };
    VertexBufferLayout {
        array_stride: size_of::<Instance>() as u64,
        step_mode: VertexStepMode::Instance,
        attributes: vec![
            of(10, offset_of!(Instance, pos_scale), VertexFormat::Float32x4),
            of(11, offset_of!(Instance, turn), VertexFormat::Float32x4),
            of(12, offset_of!(Instance, tilt), VertexFormat::Float32x4),
            of(13, offset_of!(Instance, shut), VertexFormat::Float32),
            of(14, offset_of!(Instance, tint), VertexFormat::Float32),
        ],
    }
}

/// A pipeline over the mesh pipeline's descriptor: its shader, and the
/// cover's layout, which takes the mesh's place at group 2.
trait BatchPipeline: Resource + SpecializedMeshPipeline<Key = BatchKey> {
    fn parts(&self) -> (&Handle<Shader>, &MeshPipeline, &BindGroupLayoutDescriptor);
    fn two_sided(&self) -> bool { false }

    /// The mesh pipeline's descriptor for the key, its view layouts and
    /// shader defs kept, with the stand's shader, the instance buffer as a
    /// second vertex buffer, and the cover's layout in the mesh's place.
    /// The prepass's drawing differs in its fragment stage alone — the
    /// silhouette, written to depth and to no colour target — so the
    /// depth the opaque pass tests against is the depth this wrote.
    fn batch_descriptor(&self, key: BatchKey, layout: &MeshVertexBufferLayoutRef, label: &'static str) -> Result<RenderPipelineDescriptor, SpecializedMeshPipelineError> {
        let (shader, mesh_pipeline, group) = self.parts();
        let mut descriptor = mesh_pipeline.specialize(key.view, layout)?;
        descriptor.label = Some(if key.depth_only { format!("{label}_depth").into() } else { label.into() });
        descriptor.vertex.shader = shader.clone();
        descriptor.vertex.shader_defs.push(material_group());
        descriptor.vertex.buffers.push(instance_layout());
        if let Some(fragment) = descriptor.fragment.as_mut() {
            fragment.shader = shader.clone();
            fragment.shader_defs.push(material_group());
            if key.depth_only {
                fragment.entry_point = Some(DEPTH_ENTRY.into());
                fragment.targets.clear();
            } else {
                fragment.entry_point = Some(COLOUR_ENTRY.into());
            }
        }
        // Where the prepass has already written this silhouette, the
        // colour pass only tests against it. Writing it again would make
        // the hardware hold the depth test back until the shader's
        // discards are known, and everything behind a tree would be
        // shaded before being thrown away.
        if !key.depth_only && key.view.contains(MeshPipelineKey::DEPTH_PREPASS) {
            if let Some(depth_stencil) = descriptor.depth_stencil.as_mut() {
                depth_stencil.depth_write_enabled = Some(false);
            }
        }
        if self.two_sided() {
            descriptor.primitive.cull_mode = None;
        }
        // The mesh pipeline binds the view at 0, its binding arrays at 1
        // and the mesh at 2; the cover's group takes the mesh's place.
        descriptor.layout.truncate(2);
        descriptor.layout.push(group.clone());
        Ok(descriptor)
    }
}

#[derive(Resource)]
pub struct ModelPipeline {
    shader: Handle<Shader>,
    mesh_pipeline: MeshPipeline,
    layout: BindGroupLayoutDescriptor,
    bind_group_layout: BindGroupLayout,
}

impl ModelPipeline {
    /// The group the models are drawn with.
    pub fn layout(&self) -> &BindGroupLayoutDescriptor {
        &self.layout
    }
}

#[derive(Resource)]
struct CardPipeline {
    shader: Handle<Shader>,
    mesh_pipeline: MeshPipeline,
    layout: BindGroupLayoutDescriptor,
    bind_group_layout: BindGroupLayout,
}

fn init_pipelines(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    mesh_pipeline: Res<MeshPipeline>,
    render_device: Res<RenderDevice>,
) {
    let cover = BindGroupLayoutEntries::sequential(
        ShaderStages::VERTEX_FRAGMENT,
        (
            uniform_buffer::<CoverUniform>(false),
            storage_buffer_read_only::<Mat4>(false),
            // The land's horizons, read a texel at a time.
            texture_2d_array(TextureSampleType::Float { filterable: false }),
        ),
    );
    commands.insert_resource(ModelPipeline {
        shader: asset_server.load(MODEL_SHADER),
        mesh_pipeline: mesh_pipeline.clone(),
        layout: BindGroupLayoutDescriptor::new("models_cover", &cover),
        bind_group_layout: render_device.create_bind_group_layout("models_cover", &cover),
    });
    let card = BindGroupLayoutEntries::sequential(
        ShaderStages::VERTEX_FRAGMENT,
        (
            uniform_buffer::<CoverUniform>(false),
            storage_buffer_read_only::<Mat4>(false),
            texture_2d_array(TextureSampleType::Float { filterable: false }),
            uniform_buffer::<CardUniform>(false),
            texture_2d_array(TextureSampleType::Float { filterable: true }),
            sampler(SamplerBindingType::Filtering),
        ),
    );
    commands.insert_resource(CardPipeline {
        shader: asset_server.load(CARD_SHADER),
        mesh_pipeline: mesh_pipeline.clone(),
        layout: BindGroupLayoutDescriptor::new("cards_cover", &card),
        bind_group_layout: render_device.create_bind_group_layout("cards_cover", &card),
    });
}

impl BatchPipeline for ModelPipeline {
    fn parts(&self) -> (&Handle<Shader>, &MeshPipeline, &BindGroupLayoutDescriptor) {
        (&self.shader, &self.mesh_pipeline, &self.layout)
    }
}

impl SpecializedMeshPipeline for ModelPipeline {
    type Key = BatchKey;

    fn specialize(&self, key: Self::Key, layout: &MeshVertexBufferLayoutRef) -> Result<RenderPipelineDescriptor, SpecializedMeshPipelineError> {
        self.batch_descriptor(key, layout, "models")
    }
}

impl BatchPipeline for CardPipeline {
    fn parts(&self) -> (&Handle<Shader>, &MeshPipeline, &BindGroupLayoutDescriptor) {
        (&self.shader, &self.mesh_pipeline, &self.layout)
    }

    /// A card is seen from either side as the camera swings round it.
    fn two_sided(&self) -> bool { true }
}

impl SpecializedMeshPipeline for CardPipeline {
    type Key = BatchKey;

    fn specialize(&self, key: Self::Key, layout: &MeshVertexBufferLayoutRef) -> Result<RenderPipelineDescriptor, SpecializedMeshPipelineError> {
        self.batch_descriptor(key, layout, "cards")
    }
}

/// A phase a stand is drawn into. The depth prepass takes it for its
/// silhouette alone; the opaque pass after that shades what is left
/// showing. Both draw the same instances through the same vertex stage,
/// so a fragment's depth is the one already in the buffer, and of an
/// overlapping stand only the nearest is ever shaded.
trait BatchPhase: BinnedPhaseItem {
    /// Whether the phase takes the batch for its depth alone.
    const DEPTH_ONLY: bool;

    fn keys(
        draw_function: DrawFunctionId,
        pipeline: CachedRenderPipelineId,
        slabs: Option<MeshSlabs>,
        asset_id: UntypedAssetId,
    ) -> (Self::BatchSetKey, Self::BinKey);
}

impl BatchPhase for Opaque3dPrepass {
    const DEPTH_ONLY: bool = true;

    fn keys(
        draw_function: DrawFunctionId,
        pipeline: CachedRenderPipelineId,
        slabs: Option<MeshSlabs>,
        asset_id: UntypedAssetId,
    ) -> (Self::BatchSetKey, Self::BinKey) {
        (
            OpaqueNoLightmap3dBatchSetKey {
                draw_function,
                pipeline,
                material_bind_group_index: None,
                slabs: slabs.unwrap_or_default(),
            },
            OpaqueNoLightmap3dBinKey { asset_id },
        )
    }
}

impl BatchPhase for Opaque3d {
    const DEPTH_ONLY: bool = false;

    fn keys(
        draw_function: DrawFunctionId,
        pipeline: CachedRenderPipelineId,
        slabs: Option<MeshSlabs>,
        asset_id: UntypedAssetId,
    ) -> (Self::BatchSetKey, Self::BinKey) {
        (
            Opaque3dBatchSetKey {
                draw_function,
                pipeline,
                material_bind_group_index: None,
                slabs: slabs.unwrap_or_default(),
                lightmap_slab: None,
            },
            Opaque3dBinKey { asset_id },
        )
    }
}

/// Each stand of `S` goes into each view's `I` phase with `P` specialised
/// for its mesh and drawn by `D`, unbatched: the stand batches itself. A
/// view without a phase of that kind — one drawn with no depth prepass —
/// is passed over.
#[allow(clippy::too_many_arguments)]
fn queue_stands<S: Stand, P: BatchPipeline, D: 'static, I: BatchPhase>(
    pipeline_cache: Res<PipelineCache>,
    batch_pipeline: Res<P>,
    mut pipelines: ResMut<SpecializedMeshPipelines<P>>,
    mut phases: ResMut<ViewBinnedRenderPhases<I>>,
    draw_functions: Res<DrawFunctions<I>>,
    views: Query<(&RenderVisibleEntities, &ExtractedView)>,
    view_keys: Res<ViewKeyCache>,
    meshes: Res<RenderAssets<RenderMesh>>,
    render_mesh_instances: Res<RenderMeshInstances>,
    mesh_allocator: Res<MeshAllocator>,
    timers: Res<crate::resources::Metrics>,
) {
    let _t = timers.time(if I::DEPTH_ONLY { S::DEPTH_TIMER } else { S::TIMER });
    let draw_function = draw_functions.read().id::<D>();
    for (visible, view) in &views {
        let Some(phase) = phases.get_mut(&view.retained_view_entity) else { continue };
        // The view's own key, as the mesh pipeline computed it: its
        // prepasses and samples pick the view layout the bind group holds.
        let Some(&view_key) = view_keys.get(&view.retained_view_entity) else { continue };
        let Some(class) = visible.get::<S>() else { continue };
        for &(render_entity, main_entity) in class.entities_cpu_culling.iter() {
            let Some(mesh_instance) = render_mesh_instances.render_mesh_queue_data(main_entity) else { continue };
            let Some(mesh) = meshes.get(mesh_instance.mesh_asset_id()) else { continue };
            let key = BatchKey {
                view: view_key | MeshPipelineKey::from_primitive_topology_and_strip_index(mesh.primitive_topology(), mesh.index_format()),
                depth_only: I::DEPTH_ONLY,
            };
            let pipeline = match pipelines.specialize(&pipeline_cache, &batch_pipeline, key, &mesh.layout) {
                Ok(pipeline) => pipeline,
                Err(e) => {
                    warn_once!("cover: no pipeline for this mesh and view: {e:?}");
                    continue;
                }
            };
            let slabs = mesh_allocator.mesh_slabs(&mesh_instance.mesh_asset_id());
            let (batch_set_key, bin_key) = I::keys(draw_function, pipeline, slabs, mesh_instance.mesh_asset_id().into());
            // The phase remembers which bin an entity was in and `add`
            // does not move it: when the key changes — a different sample
            // count, a new pipeline — the stale bin keeps the stand and
            // draws it against a pass it no longer matches. Evicting first
            // costs a lookup and leaves exactly one bin holding each.
            phase.remove(main_entity);
            phase.add(
                batch_set_key,
                bin_key,
                (render_entity, main_entity),
                mesh_instance.current_uniform_index,
                BinnedRenderPhaseType::UnbatchableMesh,
            );
        }
    }
}

/// Each region's frame and box by slot, as of this frame: read from the
/// regions themselves as the render world takes the frame, so the render
/// origin's moves arrive with it. A region's frame moves it and never
/// turns it, so its box goes with where it is moved to. A slot no region
/// holds has no box, nor has one whose region is hidden, and nothing without
/// a box is drawn.
#[derive(Resource, Default)]
pub struct RegionTable {
    frames: Vec<Mat4>,
    bounds: Vec<Option<(Vec3A, Aabb)>>,
}

fn extract_region_table(mut table: ResMut<RegionTable>, stands: Extract<Res<Stands>>, transforms: Extract<Query<(&GlobalTransform, &InheritedVisibility)>>) {
    let slots = stands.slots as usize;
    table.frames.clear();
    // A binding is never empty, so the table holds one frame at least.
    table.frames.resize(slots.max(1), Mat4::IDENTITY);
    table.bounds.clear();
    table.bounds.resize(slots, None);
    for (entity, slot, bounds) in stands.regions() {
        let Some((transform, _)) = transforms.get(entity).ok().filter(|(_, shown)| shown.get()) else { continue };
        table.frames[slot as usize] = transform.to_matrix();
        table.bounds[slot as usize] = Some((transform.translation_vec3a(), *bounds));
    }
}

/// The cover's uniform and table of frames, written once a frame, and
/// the groups that bind them: one for the models, and one for each card
/// texture standing. A bind group holds the buffers it was made against,
/// so all of them go when either is re-allocated.
#[derive(Resource, Default)]
pub struct CoverBuffers {
    cover: UniformBuffer<CoverUniform>,
    frames: StorageBuffer<Vec<Mat4>>,
    held: Option<(BufferId, BufferId)>,
    models: Option<BindGroup>,
    /// One per card texture: a card's group binds its model's pictures
    /// and their frames beside the cover's.
    cards: HashMap<AssetId<Image>, BindGroup>,
}

fn prepare_cover_buffers(
    render_device: Res<RenderDevice>,
    render_queue: Res<RenderQueue>,
    band: Option<Res<CardBand>>,
    marked: Option<Res<Marked>>,
    table: Res<RegionTable>,
    buffers: ResMut<CoverBuffers>,
    timers: Res<crate::resources::Metrics>,
) {
    let _t = timers.time(&common::metrics::client::REGIONS);
    let buffers = buffers.into_inner();
    let ring = band.map_or(Vec4::ZERO, |b| Vec4::new(b.center.x, b.center.y, b.inner, b.overlap));
    let marked = marked.and_then(|m| m.0).map_or(Vec4::ZERO, |mark| mark.foot.extend(1.0));
    buffers.cover.set(CoverUniform { band: ring, marked, near_fade: NEAR_FADE_RADIUS });
    buffers.cover.write_buffer(&render_device, &render_queue);
    buffers.frames.set(table.frames.clone());
    buffers.frames.write_buffer(&render_device, &render_queue);
    let held = buffers.cover.buffer().map(Buffer::id).zip(buffers.frames.buffer().map(Buffer::id));
    if buffers.held != held {
        buffers.held = held;
        buffers.models = None;
        buffers.cards.clear();
    }
}

/// The groups that read the cover's buffers: one for the models, and one
/// for each card texture standing. A card stand whose texture is not on
/// the GPU yet has no group, and the draw skips it.
fn prepare_cover_bind_groups(
    model_pipeline: Res<ModelPipeline>,
    card_pipeline: Res<CardPipeline>,
    render_device: Res<RenderDevice>,
    images: Res<RenderAssets<GpuImage>>,
    horizon: Res<HorizonCells>,
    buffers: ResMut<CoverBuffers>,
    cards: Query<&CardStand>,
    timers: Res<crate::resources::Metrics>,
) {
    let _t = timers.time(&common::metrics::client::BGROUPS);
    let CoverBuffers { cover, frames, models, cards: groups, .. } = buffers.into_inner();
    let (Some(cover), Some(frames)) = (cover.binding(), frames.binding()) else { return };
    // The one texture from the first frame on: a reading changes its
    // texels and never the view these groups hold.
    let Some(horizon) = images.get(&horizon.0) else { return };
    if models.is_none() {
        *models = Some(render_device.create_bind_group(
            "models_cover",
            &model_pipeline.bind_group_layout,
            &BindGroupEntries::sequential((cover.clone(), frames.clone(), &horizon.texture_view)),
        ));
    }
    for stand in &cards {
        let id = stand.cards.texture.id();
        if groups.contains_key(&id) {
            continue;
        }
        let Some(image) = images.get(&stand.cards.texture) else { continue };
        let mut uniform = encase::UniformBuffer::new(Vec::new());
        uniform.write(&CardUniform::of(&stand.cards)).expect("a uniform of plain floats writes");
        let uniform = render_device.create_buffer_with_data(&BufferInitDescriptor {
            label: Some("cards_frames"),
            contents: uniform.as_ref(),
            usage: BufferUsages::UNIFORM,
        });
        let group = render_device.create_bind_group(
            "cards_cover",
            &card_pipeline.bind_group_layout,
            &BindGroupEntries::sequential((
                cover.clone(),
                frames.clone(),
                &horizon.texture_view,
                uniform.as_entire_binding(),
                &image.texture_view,
                &image.sampler,
            )),
        );
        groups.insert(id, group);
    }
}

/// Every view's draws of every stand, in one indirect buffer written once
/// a frame: for a view and a stand, where its draws start and how many;
/// for a view, which are its; and beside each draw the box of what it draws.
#[derive(Resource)]
pub struct StandDraws {
    args: RawBufferVec<DrawIndexedIndirectArgs>,
    boxes: RawBufferVec<DrawBox>,
    at: HashMap<(RetainedViewEntity, Entity), (u32, u32)>,
    views: HashMap<RetainedViewEntity, Range<u32>>,
}

impl Default for StandDraws {
    fn default() -> Self {
        StandDraws {
            args: RawBufferVec::new(BufferUsages::INDIRECT | BufferUsages::STORAGE),
            boxes: RawBufferVec::new(BufferUsages::STORAGE),
            at: HashMap::new(),
            views: HashMap::new(),
        }
    }
}

impl StandDraws {
    /// Which of the draws are this view's; none where it draws no cover.
    pub fn of(&self, view: RetainedViewEntity) -> Option<Range<u32>> {
        self.views.get(&view).cloned()
    }

    pub fn args(&self) -> Option<BindingResource<'_>> {
        self.args.binding()
    }

    pub fn boxes(&self) -> Option<BindingResource<'_>> {
        self.boxes.binding()
    }
}

/// A stand's mesh as an indirect draw names it: its index count and where
/// its indices and vertices sit in their slabs.
struct StandMesh {
    entity: Entity,
    ranges: Arc<Vec<StandRange>>,
    index_count: u32,
    first_index: u32,
    base_vertex: i32,
    models: bool,
}

/// For each view drawing the cover and each stand, the patches the view
/// can see, as one indirect draw each of the stand's mesh. The sun's shadow
/// maps are views too, each of what may cast into it, and only models do.
#[allow(clippy::too_many_arguments)]
pub fn prepare_stand_draws(
    render_device: Res<RenderDevice>,
    render_queue: Res<RenderQueue>,
    draws: ResMut<StandDraws>,
    table: Res<RegionTable>,
    culling: Res<Culling>,
    views: Query<(&ExtractedView, Option<&LightEntity>)>,
    phases: Res<ViewBinnedRenderPhases<Opaque3d>>,
    model_stands: Query<(Entity, &MainEntity, &ModelStand)>,
    card_stands: Query<(Entity, &MainEntity, &CardStand)>,
    meshes: Res<RenderAssets<RenderMesh>>,
    render_mesh_instances: Res<RenderMeshInstances>,
    mesh_allocator: Res<MeshAllocator>,
    timers: Res<crate::resources::Metrics>,
) {
    let _t = timers.time(&common::metrics::client::STAND_DRAWS);
    let draws = draws.into_inner();
    draws.args.clear();
    draws.boxes.clear();
    draws.at.clear();
    draws.views.clear();
    let mut stand_meshes = Vec::new();
    let stands = model_stands
        .iter()
        .map(|(e, m, s)| (e, *m, s.draw(), true))
        .chain(card_stands.iter().map(|(e, m, s)| (e, *m, s.draw(), false)));
    for (entity, main_entity, stand, models) in stands {
        if stand.0.is_empty() {
            continue;
        }
        let Some(instance) = render_mesh_instances.render_mesh_queue_data(main_entity) else { continue };
        let id = instance.mesh_asset_id();
        let Some(mesh) = meshes.get(id) else { continue };
        let RenderMeshBufferInfo::Indexed { count, .. } = mesh.buffer_info else { continue };
        let (Some(vertices), Some(indices)) = (mesh_allocator.mesh_vertex_slice(&id), mesh_allocator.mesh_index_slice(&id)) else {
            continue;
        };
        stand_meshes.push(StandMesh { entity, ranges: stand.0.clone(), index_count: count, first_index: indices.range.start, base_vertex: vertices.range.start as i32, models });
    }
    let (mut models, mut cards, mut triangles) = ([0u32; 2], [0u32; 2], 0u64);
    for (view, light) in &views {
        let casts = matches!(light, Some(LightEntity::Directional { .. }));
        if !casts && !phases.contains_key(&view.retained_view_entity) {
            continue;
        }
        let sight = Sight::of(view);
        // Each region the view sees, by its slot: where it stands, and its
        // box as drawn.
        let seen: Vec<Option<(Vec3A, Aabb)>> = table.bounds.iter().map(|b| b.and_then(|(at, bounds)| Some((at, sight.framed(&bounds, at)?)))).collect();
        let of_view = draws.args.len() as u32;
        for stand in stand_meshes.iter().filter(|stand| stand.models || !casts) {
            let start = draws.args.len() as u32;
            let mut drawn = 0;
            let mut draw = |bounds: Aabb, first_instance: u32, instance_count: u32| {
                draws.args.push(DrawIndexedIndirectArgs {
                    index_count: stand.index_count,
                    instance_count,
                    first_index: stand.first_index,
                    base_vertex: stand.base_vertex,
                    first_instance,
                });
                draws.boxes.push(bounds.into());
                drawn += instance_count;
            };
            for range in stand.ranges.iter() {
                let Some(&Some((at, bounds))) = seen.get(range.slot as usize) else { continue };
                if *culling == Culling::Regions {
                    draw(bounds, range.start, range.count);
                    continue;
                }
                let mut first = range.start;
                for patch in range.patches.iter() {
                    if let Some(bounds) = sight.sees(&patch.bounds, at) {
                        draw(bounds, first, patch.count);
                    }
                    first += patch.count;
                }
            }
            let count = draws.args.len() as u32 - start;
            if count > 0 {
                draws.at.insert((view.retained_view_entity, stand.entity), (start, count));
            }
            if casts {
                continue;
            }
            let told = if stand.models { &mut models } else { &mut cards };
            told[0] += drawn;
            told[1] += count;
            triangles += drawn as u64 * stand.index_count as u64 / 3;
        }
        draws.views.insert(view.retained_view_entity, of_view..draws.args.len() as u32);
    }
    draws.args.write_buffer(&render_device, &render_queue);
    draws.boxes.write_buffer(&render_device, &render_queue);
    timers.record(ModelStand::DRAWN, models[0]);
    timers.record(ModelStand::DRAWS, models[1]);
    timers.record(CardStand::DRAWN, cards[0]);
    timers.record(CardStand::DRAWS, cards[1]);
    let cover = &common::metrics::client::COVER;
    timers.record(&cover.draws, models[1] + cards[1]);
    timers.record(&cover.instances, models[0] + cards[0]);
    timers.record(&cover.triangles, triangles as f64);
}

type DrawModels = (
    SetItemPipeline,
    SetMeshViewBindGroup<0>,
    SetMeshViewBindingArrayBindGroup<1>,
    SetModelGroup<2>,
    DrawStand,
);

type DrawCards = (
    SetItemPipeline,
    SetMeshViewBindGroup<0>,
    SetMeshViewBindingArrayBindGroup<1>,
    SetCardGroup<2>,
    DrawStand,
);

/// The cover's group for the models.
pub struct SetModelGroup<const I: usize>;

impl<P: PhaseItem, const I: usize> RenderCommand<P> for SetModelGroup<I> {
    type Param = SRes<CoverBuffers>;
    type ViewQuery = ();
    type ItemQuery = ();

    fn render<'w>(
        _item: &P,
        _view: (),
        _entity: Option<()>,
        buffers: SystemParamItem<'w, '_, Self::Param>,
        pass: &mut TrackedRenderPass<'w>,
    ) -> RenderCommandResult {
        let Some(group) = buffers.into_inner().models.as_ref() else { return RenderCommandResult::Skip };
        pass.set_bind_group(I, group, &[]);
        RenderCommandResult::Success
    }
}

/// The cover's group for this stand's card texture.
struct SetCardGroup<const I: usize>;

impl<P: PhaseItem, const I: usize> RenderCommand<P> for SetCardGroup<I> {
    type Param = SRes<CoverBuffers>;
    type ViewQuery = ();
    type ItemQuery = Read<CardStand>;

    fn render<'w>(
        _item: &P,
        _view: (),
        stand: Option<&'w CardStand>,
        buffers: SystemParamItem<'w, '_, Self::Param>,
        pass: &mut TrackedRenderPass<'w>,
    ) -> RenderCommandResult {
        let Some(stand) = stand else { return RenderCommandResult::Skip };
        let Some(group) = buffers.into_inner().cards.get(&stand.cards.texture.id()) else { return RenderCommandResult::Skip };
        pass.set_bind_group(I, group, &[]);
        RenderCommandResult::Success
    }
}

/// A stand's draws for this view in one call: the stand's mesh, the
/// instance buffer, and the view's indirect draws of it.
pub struct DrawStand;

impl<P: PhaseItem> RenderCommand<P> for DrawStand {
    type Param = (SRes<StandDraws>, SRes<Instances>, SRes<RenderMeshInstances>, SRes<MeshAllocator>, SRes<RenderAssets<RenderMesh>>);
    type ViewQuery = Read<ExtractedView>;
    type ItemQuery = ();

    fn render<'w>(
        item: &P,
        view: &'w ExtractedView,
        _stand: Option<()>,
        (draws, instances, render_mesh_instances, mesh_allocator, meshes): SystemParamItem<'w, '_, Self::Param>,
        pass: &mut TrackedRenderPass<'w>,
    ) -> RenderCommandResult {
        let draws = draws.into_inner();
        let mesh_allocator = mesh_allocator.into_inner();
        let Some(instances) = instances.into_inner().0.as_ref() else { return RenderCommandResult::Skip };
        let Some(&(start, count)) = draws.at.get(&(view.retained_view_entity, item.entity())) else {
            return RenderCommandResult::Skip;
        };
        let Some(args) = draws.args.buffer() else { return RenderCommandResult::Skip };
        let Some(mesh_instance) = render_mesh_instances.render_mesh_queue_data(item.main_entity()) else {
            return RenderCommandResult::Skip;
        };
        let id = mesh_instance.mesh_asset_id();
        let Some(gpu_mesh) = meshes.into_inner().get(id) else { return RenderCommandResult::Skip };
        let RenderMeshBufferInfo::Indexed { index_format, .. } = gpu_mesh.buffer_info else { return RenderCommandResult::Skip };
        let (Some(vertices), Some(indices)) = (mesh_allocator.mesh_vertex_slice(&id), mesh_allocator.mesh_index_slice(&id)) else {
            return RenderCommandResult::Skip;
        };
        pass.set_vertex_buffer(0, vertices.buffer.slice(..));
        pass.set_vertex_buffer(1, instances.slice(..));
        pass.set_index_buffer(indices.buffer.slice(..), index_format);
        pass.multi_draw_indexed_indirect(args, start as u64 * size_of::<DrawIndexedIndirectArgs>() as u64, count);
        RenderCommandResult::Success
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs taken share nothing of the buffer, and once all are given back
    /// nothing of it is taken, whatever order they came and went in.
    #[test]
    fn runs_taken_share_nothing_and_come_back_whole() {
        let mut runs = Runs::default();
        let mut taken: Vec<Range<u32>> = Vec::new();
        let mut furthest = 0;
        for i in 0..400u32 {
            if i % 3 == 2 {
                runs.give(taken.swap_remove((i as usize * 31) % taken.len()));
            }
            let count = i * 7919 % 97 + 1;
            let run = runs.take(count);
            assert_eq!(run.len(), count as usize);
            assert!(taken.iter().all(|other| run.end <= other.start || other.end <= run.start), "{run:?} lies over another");
            taken.push(run);
            furthest = furthest.max(runs.end);
        }
        let held: u32 = taken.iter().map(|run| run.len() as u32).sum();
        assert!(furthest < 2 * held, "what is given back is taken again: {furthest} for {held}");
        while !taken.is_empty() {
            runs.give(taken.swap_remove(taken.len() / 2));
        }
        assert!(runs.free.is_empty() && runs.end == 0);
    }

    /// A cover cut in several stands every instance once, each patch whole
    /// with its box, and none of them holds more than it may.
    #[test]
    fn a_cover_in_pieces_stands_the_same() {
        let part = |k: usize, count: usize| {
            let placed = (0..count).map(|i| Placed { instance: Instance::model(Vec3::new(k as f32, 0.0, i as f32), 0.0, Quat::IDENTITY, 1.0), reach: 1.0, hangs: false, patch: (i as i32 / 6, 0) });
            CoverPart::new(StandKey::Model(Kind::Pine, k), Handle::default(), None, placed.collect())
        };
        let told = |covers: &[RegionCover]| {
            let mut told = Vec::new();
            for part in covers.iter().flat_map(|cover| &cover.parts) {
                let mut first = 0;
                for patch in part.patches.iter() {
                    let run = &part.instances[first..][..patch.count as usize];
                    first += run.len();
                    told.push(format!("{:?} {:?} {:?}", part.key, patch.bounds, run.iter().map(|i| i.pos_scale).collect::<Vec<_>>()));
                }
                assert_eq!(first, part.instances.len());
            }
            told.sort();
            told
        };
        let counts = [50, 3, 0, 40, 17];
        let cover = || RegionCover::new(counts.iter().enumerate().filter(|(_, count)| **count > 0).map(|(k, &count)| part(k, count)).collect());
        for (most, pieces) in [(20, 6..=9), (1000, 1..=1), (4, 19..=20)] {
            let cut = cover().cut(most);
            assert!(pieces.contains(&cut.len()), "{} covers of {most}", cut.len());
            let sizes = cut.iter().map(|cover| cover.parts.iter().map(|part| part.instances.len()).sum::<usize>());
            assert!(sizes.clone().all(|size| size > 0 && size <= most.max(6)), "{:?}", sizes.collect::<Vec<_>>());
            assert_eq!(told(&cut), told(&[cover()]));
        }
    }

    /// Each stand draws what every region standing has of its model and
    /// nothing else, each instance in its own region's frame, as regions
    /// come, change and go.
    #[test]
    fn a_stand_draws_what_its_regions_stand() {
        let key = |k: usize| StandKey::Model(Kind::Pine, k);
        // A region's cover: so many instances of each variation, each told
        // apart by its place.
        let cover = |region: usize, counts: &[usize]| {
            let parts = counts.iter().enumerate().filter(|(_, count)| **count > 0).map(|(k, &count)| {
                let placed = (0..count).map(|i| Placed { instance: Instance::model(Vec3::new(region as f32, k as f32, i as f32), 0.0, Quat::IDENTITY, 1.0), reach: 1.0, hangs: false, patch: (i as i32 / 4, 0) });
                CoverPart::new(key(k), Handle::default(), None, placed.collect())
            });
            RegionCover::new(parts.collect())
        };
        let mut world = World::new();
        let entities: Vec<Entity> = (0..4).map(|_| world.spawn_empty().id()).collect();
        let (mut stands, mut buffer) = (Stands::default(), vec![Instance::model(Vec3::MAX, 0.0, Quat::IDENTITY, 0.0); 256]);
        let mut held: HashMap<usize, Vec<usize>> = HashMap::new();
        let steps: [(usize, Option<&[usize]>); 8] = [(0, Some(&[5, 9])), (1, Some(&[3, 0, 7])), (2, Some(&[0, 6])), (1, None), (3, Some(&[2, 2])), (0, Some(&[11, 1])), (2, None), (1, Some(&[4, 4, 4]))];
        for (region, counts) in steps {
            stands.let_go(entities[region]);
            held.remove(&region);
            if let Some(counts) = counts {
                let (start, written) = stands.stand(entities[region], &cover(region, counts));
                buffer[start as usize..][..written.len()].copy_from_slice(&written);
                held.insert(region, counts.to_vec());
            }
            for k in 0..3 {
                let mut drawn = stands.stands.get(&key(k)).map_or(Vec::new(), |stand| {
                    stand.draw.0.iter().flat_map(|range| {
                        assert_eq!(range.patches.iter().map(|patch| patch.count).sum::<u32>(), range.count);
                        buffer[range.start as usize..][..range.count as usize].iter().map(|i| (i.pos_scale[0] as usize, i.pos_scale[1] as usize, i.pos_scale[2] as usize, i.turn[3] as u32 == range.slot))
                    }).collect()
                });
                drawn.sort();
                let mut stood: Vec<_> = held.iter().flat_map(|(&region, counts)| (0..counts.get(k).copied().unwrap_or(0)).map(move |i| (region, k, i, true))).collect();
                stood.sort();
                assert_eq!(drawn, stood, "variation {k} after region {region}");
            }
            for (&region, _) in &held {
                let slot = stands.regions[&entities[region]].slot;
                assert_eq!(stands.regions.values().filter(|other| other.slot == slot).count(), 1);
            }
        }
    }

    /// A part's instances come out patch by patch, none lost, each patch's
    /// box holding everything in it from the foot up, and the region's box
    /// holding every patch's.
    #[test]
    fn a_part_lies_patch_by_patch() {
        let placed = (0..200i32).map(|i| {
            let at = Vec3::new((i * 37 % 101) as f32, (i % 7) as f32, (i * 53 % 97) as f32);
            Placed { instance: Instance::card(at, 0.0, 1.0, i as u32, 3.0), reach: 1.0 + (i % 3) as f32, hangs: false, patch: (at.x as i32 / 20, at.z as i32 / 20) }
        });
        let part = CoverPart::new(StandKey::Model(Kind::Pine, 0), Handle::default(), None, placed.collect());
        let mut named: Vec<u32> = part.instances.iter().map(|i| i.turn[0] as u32).collect();
        named.sort();
        assert_eq!(named, (0..200).collect::<Vec<_>>());
        assert_eq!(part.patches.iter().map(|p| p.count).sum::<u32>(), 200);
        let cover = RegionCover::new(vec![part]);
        let part = &cover.parts[0];
        let mut first = 0;
        for patch in part.patches.iter() {
            let run = &part.instances[first..first + patch.count as usize];
            first += patch.count as usize;
            let (lo, hi) = (patch.bounds.min(), patch.bounds.max());
            let wide = hi - lo;
            assert!(wide.x <= 26.0 && wide.z <= 26.0, "a patch {wide} across");
            for i in run {
                let [x, y, z, _] = i.pos_scale;
                let reach = 1.0 + (i.turn[0] as u32 % 3) as f32;
                assert!(lo.x <= x - reach + 1e-3 && lo.y <= y && hi.x >= x + reach - 1e-3 && hi.y >= y + reach - 1e-3 && hi.z >= z + reach - 1e-3);
            }
            assert!(cover.bounds.min().cmple(lo + 1e-3).all() && cover.bounds.max().cmpge(hi - 1e-3).all());
        }
    }
}
