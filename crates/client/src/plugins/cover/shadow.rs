//! The shadows of what stands on the ground: every stand of models drawn
//! into each of the sun's shadow maps, from the one instance buffer the
//! camera draws it from, the patches each map can hold and no other
//! (`draw::prepare_stand_draws`). A stand has no material, so Bevy queues it
//! into no shadow map of its own accord. Cards cast none: the maps reach as
//! far as the tiles, and past them is all cards.

use bevy::core_pipeline::core_3d::CORE_3D_DEPTH_FORMAT;
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{LightEntity, PrepassPipeline, RenderMeshInstances, SetPrepassViewBindGroup, SetPrepassViewEmptyBindGroup, Shadow, ShadowBatchSetKey, ShadowBinKey};
use bevy::prelude::*;
use bevy::render::mesh::{allocator::MeshAllocator, RenderMesh};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_phase::{AddRenderCommand, BinnedRenderPhaseType, DrawFunctions, InputUniformIndex, SetItemPipeline, ViewBinnedRenderPhases};
use bevy::render::render_resource::*;
use bevy::render::sync_world::MainEntity;
use bevy::render::view::ExtractedView;
use bevy::render::{Render, RenderApp, RenderStartup, RenderSystems};

use super::draw::{instance_layout, material_group, DrawStand, ModelPipeline, ModelStand, SetModelGroup};

type DrawShadows = (SetItemPipeline, SetPrepassViewBindGroup<0>, SetPrepassViewEmptyBindGroup<1>, SetModelGroup<2>, DrawStand<ModelStand>);

pub struct CoverShadowPlugin;

impl Plugin for CoverShadowPlugin {
    fn build(&self, app: &mut App) {
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else { return };
        render_app
            .init_resource::<SpecializedMeshPipelines<ShadowPipeline>>()
            .add_render_command::<Shadow, DrawShadows>()
            .add_systems(RenderStartup, load_shader)
            .add_systems(Render, queue_shadows.in_set(RenderSystems::Queue));
    }
}

#[derive(Resource)]
struct ShadowShader(Handle<Shader>);

fn load_shader(mut commands: Commands, asset_server: Res<AssetServer>) {
    commands.insert_resource(ShadowShader(asset_server.load("shaders/cover_shadow.wesl")));
}

/// The pipeline every stand of models is cast with: the shadow maps' view,
/// and the group the models are drawn with.
struct ShadowPipeline {
    shader: Handle<Shader>,
    layout: Vec<BindGroupLayoutDescriptor>,
}

impl SpecializedMeshPipeline for ShadowPipeline {
    type Key = ();

    fn specialize(&self, _key: (), layout: &MeshVertexBufferLayoutRef) -> Result<RenderPipelineDescriptor, SpecializedMeshPipelineError> {
        let mesh = layout.0.get_layout(&[Mesh::ATTRIBUTE_POSITION.at_shader_location(0), Mesh::ATTRIBUTE_COLOR.at_shader_location(5)])?;
        Ok(RenderPipelineDescriptor {
            label: Some("cover_shadow".into()),
            layout: self.layout.clone(),
            vertex: VertexState { shader: self.shader.clone(), shader_defs: vec![material_group()], entry_point: Some("vertex".into()), buffers: vec![mesh, instance_layout()], ..default() },
            fragment: None,
            depth_stencil: Some(DepthStencilState {
                format: CORE_3D_DEPTH_FORMAT,
                depth_write_enabled: Some(true),
                depth_compare: Some(CompareFunction::GreaterEqual),
                stencil: StencilState::default(),
                bias: DepthBiasState::default(),
            }),
            ..default()
        })
    }
}

/// Every stand of models into each of the sun's maps: which of its patches
/// a map holds is told as its draws are prepared, and a stand with none is
/// passed over there.
#[allow(clippy::too_many_arguments)]
fn queue_shadows(
    pipeline_cache: Res<PipelineCache>,
    (shader, models, prepass): (Res<ShadowShader>, Res<ModelPipeline>, Res<PrepassPipeline>),
    mut pipelines: ResMut<SpecializedMeshPipelines<ShadowPipeline>>,
    mut phases: ResMut<ViewBinnedRenderPhases<Shadow>>,
    draw_functions: Res<DrawFunctions<Shadow>>,
    maps: Query<(&LightEntity, &ExtractedView)>,
    stands: Query<(Entity, &MainEntity), With<ModelStand>>,
    meshes: Res<RenderAssets<RenderMesh>>,
    render_mesh_instances: Res<RenderMeshInstances>,
    mesh_allocator: Res<MeshAllocator>,
) {
    let draw_function = draw_functions.read().id::<DrawShadows>();
    let pipeline = ShadowPipeline { shader: shader.0.clone(), layout: vec![prepass.view_layout_no_motion_vectors.clone(), prepass.empty_layout.clone(), models.layout().clone()] };
    for (light, view) in &maps {
        if !matches!(light, LightEntity::Directional { .. }) {
            continue;
        }
        let Some(phase) = phases.get_mut(&view.retained_view_entity) else { continue };
        for (entity, &main_entity) in &stands {
            let Some(instance) = render_mesh_instances.render_mesh_queue_data(main_entity) else { continue };
            let id = instance.mesh_asset_id();
            let (Some(mesh), Some(slabs)) = (meshes.get(id), mesh_allocator.mesh_slabs(&id)) else { continue };
            let pipeline = match pipelines.specialize(&pipeline_cache, &pipeline, (), &mesh.layout) {
                Ok(pipeline) => pipeline,
                Err(e) => {
                    warn_once!("cover: no shadow pipeline for this mesh: {e:?}");
                    continue;
                }
            };
            // As in the camera's phases: a stand stays in the bin it was
            // first put in until it is taken out.
            phase.remove(main_entity);
            phase.add(
                ShadowBatchSetKey { pipeline, draw_function, material_bind_group_index: None, slabs },
                ShadowBinKey { asset_id: id.into() },
                (entity, main_entity),
                // Placed by its instances alone, it wants none of what Bevy
                // prepares for a mesh, a map at a time.
                InputUniformIndex::default(),
                BinnedRenderPhaseType::NonMesh,
            );
        }
    }
}
