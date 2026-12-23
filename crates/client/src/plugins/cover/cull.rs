//! What of the cover is drawn: the patches of it a view sees, and of
//! those the ones nothing hides.
//!
//! The first is told on the way to the draw, from a patch's box
//! ([`Sight`]): in the frustum, and over the sea's horizon. The second is
//! told on the GPU before anything is drawn: each frame's depth is taken
//! down at its end to how far the furthest of each square of the screen is,
//! and of each block of squares (`shaders/cover_depth.wesl`), and the next
//! frame leaves each draw whose box was behind that everywhere it covered
//! with no instances (`shaders/cover_cull.wesl`), for the depth prepass and
//! the opaque pass alike.
//!
//! It is the last frame's depth because this frame's is not to be had for
//! less than it saves: it takes a depth pass of the cover's own after the
//! ground's, and the whole depth copied over again. A patch is looked for a
//! square past its edges, so one a moving camera brings out from behind a
//! hill is drawn before it is in sight.

use bevy::camera::primitives::Aabb;
use bevy::core_pipeline::prepass::{node::early_prepass, DepthPrepass, ViewPrepassTextures};
use bevy::core_pipeline::{Core3d, Core3dSystems};
use bevy::ecs::entity::EntityHashMap;
use bevy::math::Vec3A;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::camera::ExtractedCamera;
use bevy::render::diagnostic::RecordDiagnostics;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::render_resource::binding_types::{
    storage_buffer_read_only_sized, storage_buffer_sized, texture_2d, texture_depth_2d, texture_depth_2d_multisampled, texture_storage_2d, uniform_buffer,
};
use bevy::render::render_resource::*;
use bevy::render::renderer::{RenderContext, RenderDevice, RenderQueue, ViewQuery};
use bevy::render::view::{ExtractedView, Msaa, RetainedViewEntity};
use bevy::render::{Extract, ExtractSchedule, Render, RenderApp, RenderStartup, RenderSystems};
use bevy::shape::ViewFrustum;
use bytemuck::{Pod, Zeroable};

use super::draw::{prepare_stand_draws, StandDraws};
use crate::resources::RenderOrigin;
use crate::systems::curve;

/// A square of the screen's side, in pixels: `SQUARE` in
/// `shaders/cover_depth.wesl` and `shaders/cover_cull.wesl`, which must
/// stay the same number.
const SQUARE: u32 = 8;

/// A block's side, in squares: `BLOCK` in the same two.
const BLOCK: u32 = 4;

/// How the furthest depth of each square and each block is kept.
const FURTHEST: TextureFormat = TextureFormat::R32Float;

/// How many squares a side, and how many draws, a workgroup of each shader
/// takes.
const SQUARES_A_GROUP: u32 = 8;
const DRAWS_A_GROUP: u32 = 64;

/// What the cover is kept from drawing. Every build draws by the last;
/// the dev console steps through them, so each is measured against the
/// others in one scene.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq, ExtractResource)]
#[extract_app(RenderApp)]
pub enum Culling {
    /// Regions out of the frustum: a far island is drawn whole.
    Regions,
    /// Patches out of the frustum or under the sea's horizon.
    Patches,
    /// Those, and patches hidden behind what the last frame drew.
    #[default]
    Hidden,
}

impl Culling {
    pub fn next(self) -> Self {
        match self {
            Culling::Regions => Culling::Patches,
            Culling::Patches => Culling::Hidden,
            Culling::Hidden => Culling::Regions,
        }
    }
}

/// What one view sees, told by where a thing's box stands.
pub struct Sight {
    /// The frustum's sides and its near plane: each a normal into it, and
    /// its distance.
    planes: [Vec4; 5],
    /// Where the camera stands; none for a light's view, which is
    /// orthographic and sees the flat world.
    eye: Option<Vec3>,
}

impl Sight {
    pub fn of(view: &ExtractedView) -> Sight {
        let sides = ViewFrustum::from_clip_from_world(&clip_from_world(view)).half_spaces;
        Sight {
            planes: std::array::from_fn(|i| sides[i].normal_d()),
            eye: (view.clip_from_view.w_axis.w != 1.0).then(|| view.world_from_view.translation()),
        }
    }

    /// `bounds` as they are drawn, moved to `at` and lowered with the
    /// world's curve; none where they are out of the frustum.
    pub fn framed(&self, bounds: &Aabb, at: Vec3A) -> Option<Aabb> {
        let drawn = match self.eye {
            Some(eye) => curve::lowered_at(bounds, at, eye),
            None => Aabb { center: bounds.center + at, ..*bounds },
        };
        // Told in single numbers: some ten thousand are, every frame.
        let ([x, y, z], [w, h, d]) = (drawn.center.to_array(), drawn.half_extents.to_array());
        let out = |p: &Vec4| p.x * x + p.y * y + p.z * z + p.w + p.x.abs() * w + p.y.abs() * h + p.z.abs() * d <= 0.0;
        (!self.planes.iter().any(out)).then_some(drawn)
    }

    /// The same, and none where they are under the sea's horizon.
    pub fn sees(&self, bounds: &Aabb, at: Vec3A) -> Option<Aabb> {
        if self.eye.is_some_and(|eye| !curve::over_horizon(bounds, at, eye)) {
            return None;
        }
        self.framed(bounds, at)
    }
}

fn clip_from_world(view: &ExtractedView) -> Mat4 {
    view.clip_from_world.unwrap_or_else(|| view.clip_from_view * view.world_from_view.to_matrix().inverse())
}

/// The box of what one draw draws, as drawn, as the shader reads it.
#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct DrawBox {
    centre: Vec4,
    half_size: Vec4,
}

impl From<Aabb> for DrawBox {
    fn from(drawn: Aabb) -> DrawBox {
        DrawBox { centre: drawn.center.extend(0.0), half_size: drawn.half_extents.extend(0.0) }
    }
}

/// A view as `shaders/cover_cull.wesl` reads it, and which of the draws
/// are its.
#[derive(Clone, Copy, ShaderType)]
struct Seen {
    clip_from_world: Mat4,
    viewport: Vec4,
    first: u32,
    count: u32,
}

/// What a view last drew, kept for its next frame.
struct Kept {
    /// The size of the target it was drawn on.
    target: UVec2,
    /// How far the furthest of each square is, and of each block.
    squares: TextureView,
    blocks: TextureView,
    /// Where it was looked from, and the view on its target; none where no
    /// frame has been read into it that this one can be told against.
    from: Option<(Mat4, Vec4)>,
    multisampled: bool,
}

/// Every view whose cover is told against what it last drew.
#[derive(Resource, Default)]
struct Views {
    kept: HashMap<RetainedViewEntity, Kept>,
    seen: DynamicUniformBuffer<Seen>,
    /// This frame's: where each view's [`Seen`] lies, and how many draws
    /// it has.
    told: EntityHashMap<(u32, u32)>,
    /// The tile the last frame was drawn about.
    about: Option<qrz::Qrz>,
}

pub struct CullPlugin;

impl Plugin for CullPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Culling>();
        app.add_plugins(ExtractResourcePlugin::<Culling>::default());
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else { return };
        render_app
            .init_resource::<Views>()
            .add_systems(RenderStartup, init_pipelines)
            .add_systems(ExtractSchedule, follow_origin)
            .add_systems(Render, prepare_views.in_set(RenderSystems::PrepareResources).after(prepare_stand_draws))
            .add_systems(Core3d, (cull.in_set(Core3dSystems::Prepass).before(early_prepass), read_depth.in_set(Core3dSystems::PostProcess)));
    }
}

/// Lets go of what every view last drew when the world is drawn about
/// another tile: it was looked at from places that are now elsewhere.
fn follow_origin(mut views: ResMut<Views>, origin: Extract<Res<RenderOrigin>>) {
    if views.about.replace(origin.tile()) != Some(origin.tile()) {
        views.kept.values_mut().for_each(|kept| kept.from = None);
    }
}

#[derive(Resource)]
struct Pipelines {
    depth_layout: BindGroupLayoutDescriptor,
    depth_layout_multisampled: BindGroupLayoutDescriptor,
    depth: CachedComputePipelineId,
    depth_multisampled: CachedComputePipelineId,
    cull_layout: BindGroupLayoutDescriptor,
    cull: CachedComputePipelineId,
}

impl Pipelines {
    fn depth(&self, multisampled: bool) -> (CachedComputePipelineId, &BindGroupLayoutDescriptor) {
        if multisampled { (self.depth_multisampled, &self.depth_layout_multisampled) } else { (self.depth, &self.depth_layout) }
    }
}

fn init_pipelines(mut commands: Commands, asset_server: Res<AssetServer>, pipeline_cache: Res<PipelineCache>) {
    let depth_layout = |label: &'static str, multisampled: bool| {
        BindGroupLayoutDescriptor::new(
            label,
            &BindGroupLayoutEntries::sequential(
                ShaderStages::COMPUTE,
                (
                    if multisampled { texture_depth_2d_multisampled() } else { texture_depth_2d() },
                    texture_storage_2d(FURTHEST, StorageTextureAccess::WriteOnly),
                    texture_storage_2d(FURTHEST, StorageTextureAccess::WriteOnly),
                ),
            ),
        )
    };
    let single = depth_layout("cover depth", false);
    let multisampled = depth_layout("cover depth (multisampled)", true);
    let cull_layout = BindGroupLayoutDescriptor::new(
        "cover cull",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::COMPUTE,
            (
                uniform_buffer::<Seen>(true),
                storage_buffer_read_only_sized(false, None),
                storage_buffer_sized(false, None),
                texture_2d(TextureSampleType::Float { filterable: false }),
                texture_2d(TextureSampleType::Float { filterable: false }),
            ),
        ),
    );
    let depth = |layout: &BindGroupLayoutDescriptor, shader_defs| {
        pipeline_cache.queue_compute_pipeline(ComputePipelineDescriptor {
            label: Some("cover depth".into()),
            layout: vec![layout.clone()],
            shader: asset_server.load("shaders/cover_depth.wesl"),
            shader_defs,
            entry_point: Some("reduce".into()),
            ..default()
        })
    };
    commands.insert_resource(Pipelines {
        depth: depth(&single, vec![]),
        depth_multisampled: depth(&multisampled, vec!["MULTISAMPLED".into()]),
        cull: pipeline_cache.queue_compute_pipeline(ComputePipelineDescriptor {
            label: Some("cover cull".into()),
            layout: vec![cull_layout.clone()],
            shader: asset_server.load("shaders/cover_cull.wesl"),
            entry_point: Some("cull".into()),
            ..default()
        }),
        depth_layout: single,
        depth_layout_multisampled: multisampled,
        cull_layout,
    });
}

/// What telling each view's draws against its last frame takes, and what
/// this frame is to be kept in for the next.
#[allow(clippy::too_many_arguments)]
fn prepare_views(
    culling: Res<Culling>,
    draws: Res<StandDraws>,
    views: Query<(Entity, &ExtractedView, &ExtractedCamera, &Msaa), With<DepthPrepass>>,
    kept: ResMut<Views>,
    pipelines: Res<Pipelines>,
    pipeline_cache: Res<PipelineCache>,
    render_device: Res<RenderDevice>,
    render_queue: Res<RenderQueue>,
) {
    let Views { kept, seen, told, .. } = kept.into_inner();
    seen.clear();
    told.clear();
    if *culling != Culling::Hidden {
        kept.clear();
        return;
    }
    kept.retain(|&of, _| views.iter().any(|(_, view, ..)| view.retained_view_entity == of));
    for (entity, view, camera, msaa) in &views {
        let (Some(of), Some(target)) = (draws.of(view.retained_view_entity), camera.physical_target_size) else { continue };
        let last = kept.get(&view.retained_view_entity).filter(|kept| kept.target == target).and_then(|kept| kept.from);
        if let Some((clip_from_world, viewport)) = last.filter(|_| !of.is_empty()) {
            let count = of.len() as u32;
            told.insert(entity, (seen.push(&Seen { clip_from_world, viewport, first: of.start, count }), count));
        }
        let multisampled = *msaa != Msaa::Off;
        // What is read this frame is good for the next only if it is read
        let read = pipeline_cache.get_compute_pipeline(pipelines.depth(multisampled).0).is_some();
        let from = read.then(|| (clip_from_world(view), view.viewport.as_vec4()));
        match kept.get_mut(&view.retained_view_entity).filter(|kept| kept.target == target) {
            Some(kept) => (kept.from, kept.multisampled) = (from, multisampled),
            None => {
                let a_texel_to = |pixels: u32| {
                    let texture = render_device.create_texture(&TextureDescriptor {
                        label: Some("cover depth"),
                        size: Extent3d { width: target.x.div_ceil(pixels), height: target.y.div_ceil(pixels), depth_or_array_layers: 1 },
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: TextureDimension::D2,
                        format: FURTHEST,
                        usage: TextureUsages::STORAGE_BINDING | TextureUsages::TEXTURE_BINDING,
                        view_formats: &[],
                    });
                    texture.create_view(&TextureViewDescriptor::default())
                };
                kept.insert(view.retained_view_entity, Kept { target, squares: a_texel_to(SQUARE), blocks: a_texel_to(SQUARE * BLOCK), from, multisampled });
            }
        }
    }
    seen.write_buffer(&render_device, &render_queue);
}

/// Leaves each of a view's draws that was hidden in its last frame with no
/// instances.
fn cull(view: ViewQuery<&ExtractedView>, views: Res<Views>, draws: Res<StandDraws>, pipelines: Res<Pipelines>, pipeline_cache: Res<PipelineCache>, mut ctx: RenderContext) {
    let Some(&(offset, count)) = views.told.get(&view.entity()) else { return };
    let Some(kept) = views.kept.get(&view.into_inner().retained_view_entity) else { return };
    let (Some(pipeline), Some(seen), Some(boxes), Some(args)) = (pipeline_cache.get_compute_pipeline(pipelines.cull), views.seen.binding(), draws.boxes(), draws.args()) else { return };
    let group = ctx.render_device().create_bind_group(
        "cover cull",
        &pipeline_cache.get_bind_group_layout(&pipelines.cull_layout),
        &BindGroupEntries::sequential((seen, boxes, args, &kept.squares, &kept.blocks)),
    );
    compute(&mut ctx, "cover_cull", pipeline, &group, &[offset], UVec2::new(count.div_ceil(DRAWS_A_GROUP), 1));
}

/// Takes a view's depth down to the furthest of each square, for its next
/// frame.
fn read_depth(view: ViewQuery<(&ExtractedView, &ViewPrepassTextures)>, views: Res<Views>, pipelines: Res<Pipelines>, pipeline_cache: Res<PipelineCache>, mut ctx: RenderContext) {
    let (view, prepass) = view.into_inner();
    let Some(kept) = views.kept.get(&view.retained_view_entity).filter(|kept| kept.from.is_some()) else { return };
    let (pipeline, layout) = pipelines.depth(kept.multisampled);
    let (Some(pipeline), Some(depth)) = (pipeline_cache.get_compute_pipeline(pipeline), prepass.depth_only_view()) else { return };
    let group = ctx.render_device().create_bind_group("cover depth", &pipeline_cache.get_bind_group_layout(layout), &BindGroupEntries::sequential((depth, &kept.squares, &kept.blocks)));
    let across = SQUARE * SQUARES_A_GROUP;
    compute(&mut ctx, "cover_depth", pipeline, &group, &[], UVec2::new(kept.target.x.div_ceil(across), kept.target.y.div_ceil(across)));
}

/// One compute pass of one dispatch, timed as `label`.
fn compute(ctx: &mut RenderContext, label: &'static str, pipeline: &ComputePipeline, group: &BindGroup, offsets: &[u32], groups: UVec2) {
    let diagnostics = ctx.diagnostic_recorder();
    let diagnostics = diagnostics.as_deref();
    let mut pass = ctx.command_encoder().begin_compute_pass(&ComputePassDescriptor { label: Some(label), timestamp_writes: None });
    let span = diagnostics.pass_span(&mut pass, label);
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, group, offsets);
    pass.dispatch_workgroups(groups.x, groups.y, 1);
    span.end(&mut pass);
}
