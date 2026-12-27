//! Cel light for what glTF scenes bring: each material a scene spawns with —
//! an actor, what it wears, what it drops — is swapped for the same
//! material extended by the cel light, so an actor is shaded by the rule
//! the ground and the cover are (`shaders/cel.wesl`). The water builds its
//! own cel material (`plugins::water`); the markers, built in code, keep
//! the standard light. A worn piece's materials are then turned to the
//! colour its item is made in, and a body's to its look's (`Dye`). A
//! material its asset gives an alpha is gel, a slime's body: drawn over all
//! that is in it and behind it, water too, and lined by the ink as a solid
//! body is.

use bevy::{
    mesh::MeshVertexBufferLayoutRef,
    pbr::{ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline},
    platform::collections::HashMap,
    prelude::*,
    render::render_resource::{AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError},
    shader::ShaderRef,
};

pub struct CelPlugin;

impl Plugin for CelPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<CelMaterial>::default())
            .init_resource::<CelMaterials>()
            .init_resource::<Dyed>();
    }
}

pub type CelMaterial = ExtendedMaterial<StandardMaterial, Cel>;

/// The cel light over a standard material, drawn down the world's curve
/// (`systems::curve`) in every pass, and the land's horizons it reads its
/// shade from (`plugins::horizon::HorizonCells`).
#[derive(Asset, AsBindGroup, TypePath, Debug, Clone, Default)]
#[bind_group_data(CelKey)]
pub struct Cel {
    #[texture(100, dimension = "2d_array", sample_type = "float", filterable = false)]
    horizon: Handle<Image>,
    /// Whether it is gel, as its asset authored it: see-through, but a body
    /// with an edge. A solid body drawn see-through for a while, a lurker,
    /// is none.
    gel: bool,
}

impl Cel {
    /// A solid thing's, shaded by the land's `horizon`.
    pub fn solid(horizon: &crate::plugins::horizon::HorizonCells) -> Self {
        Cel { horizon: horizon.0.clone(), gel: false }
    }
}

/// What of a cel material its pipeline is built by.
#[repr(C)]
#[derive(Clone, Copy, Eq, Hash, PartialEq)]
pub struct CelKey {
    gel: bool,
}

impl From<&Cel> for CelKey {
    fn from(cel: &Cel) -> Self {
        Self { gel: cel.gel }
    }
}

/// How far ahead of its place gel is sorted among what is blended, in world
/// units: past the sea's one disc and any lake, which are sorted by their
/// middles and would be painted over a body standing before them.
const GEL_AHEAD: f32 = 1000.0;

impl MaterialExtension for Cel {
    fn vertex_shader() -> ShaderRef {
        "shaders/cel_vertex.wesl".into()
    }

    fn prepass_vertex_shader() -> ShaderRef {
        "shaders/cel_vertex.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "shaders/cel_material.wesl".into()
    }

    /// Gel writes its depth as it is drawn, when all that shows through it is
    /// already there, so the ink finds its edge (`plugins::ink`).
    fn specialize(
        _: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if key.bind_group_data.gel {
            if let Some(depth) = &mut descriptor.depth_stencil {
                depth.depth_write_enabled = Some(true);
            }
            if let Some(fragment) = &mut descriptor.fragment {
                fragment.shader_defs.push("GEL".into());
            }
        }
        Ok(())
    }
}

/// Each glTF material's cel counterpart, so every actor wearing a material
/// shares one.
#[derive(Resource, Default)]
pub(crate) struct CelMaterials(HashMap<AssetId<StandardMaterial>, Handle<CelMaterial>>);

/// A glTF's materials are the ones with a path (`actors/x.glb#Material0`).
/// Every standard material is looked at each frame, not only when added, so
/// one whose asset had not loaded when its mesh spawned is swapped once it
/// has.
pub(crate) fn swap_materials(
    mut commands: Commands,
    meshes: Query<(Entity, &MeshMaterial3d<StandardMaterial>)>,
    asset_server: Res<AssetServer>,
    standard: Res<Assets<StandardMaterial>>,
    mut cel: ResMut<Assets<CelMaterial>>,
    mut swapped: ResMut<CelMaterials>,
    horizon: Res<crate::plugins::horizon::HorizonCells>,
) {
    for (entity, material) in &meshes {
        let id = material.id();
        let handle = match swapped.0.get(&id) {
            Some(handle) => handle.clone(),
            None => {
                if asset_server.get_path(id).is_none() {
                    continue;
                }
                let Some(base) = standard.get(id) else { continue };
                let mut base = base.clone();
                let gel = base.alpha_mode == AlphaMode::Blend;
                if gel {
                    base.depth_bias = GEL_AHEAD;
                }
                let handle = cel.add(CelMaterial { base, extension: Cel { horizon: horizon.0.clone(), gel } });
                swapped.0.insert(id, handle.clone());
                handle
            }
        };
        commands
            .entity(entity)
            .remove::<MeshMaterial3d<StandardMaterial>>()
            .insert(MeshMaterial3d(handle));
    }
}

/// The colour a mesh is drawn in over its material's own, linear RGB: a
/// worn piece's from the seed its item is made in, a body's from its
/// look. Set again, the mesh is drawn in the new one.
#[derive(Clone, Component, Copy, PartialEq)]
pub struct Dye(pub [f32; 3]);

/// The material a dyed mesh came in, which each dye is laid over.
#[derive(Component)]
pub(crate) struct Undyed(Handle<CelMaterial>);

/// Each cel material in each colour it has been dyed, by the colour's
/// bits, so every mesh of a material in one colour shares one.
#[derive(Resource, Default)]
pub(crate) struct Dyed(HashMap<(AssetId<CelMaterial>, [u32; 3]), Handle<CelMaterial>>);

/// Turns each mesh given a dye to its colour, once it has its cel
/// material.
pub(crate) fn dye(
    mut commands: Commands,
    meshes: Query<(Entity, &Dye, &MeshMaterial3d<CelMaterial>, Option<&Undyed>), Or<(Changed<Dye>, Without<Undyed>)>>,
    mut cel: ResMut<Assets<CelMaterial>>,
    mut dyed: ResMut<Dyed>,
) {
    for (entity, &Dye(rgb), material, undyed) in &meshes {
        let came = undyed.map_or(&material.0, |undyed| &undyed.0);
        let key = (came.id(), rgb.map(f32::to_bits));
        let handle = match dyed.0.get(&key) {
            Some(handle) => handle.clone(),
            None => {
                let Some(mut painted) = cel.get(came).cloned() else { continue };
                let alpha = painted.base.base_color.alpha();
                painted.base.base_color = Color::linear_rgba(rgb[0], rgb[1], rgb[2], alpha);
                let handle = cel.add(painted);
                dyed.0.insert(key, handle.clone());
                handle
            }
        };
        commands.entity(entity).insert((Undyed(came.clone()), MeshMaterial3d(handle)));
    }
}
