//! Cel light for what glTF scenes bring: each material a scene spawns with —
//! an actor, what it wears, what it drops — is swapped for the same
//! material extended by the cel light, so an actor is shaded by the rule
//! the ground and the cover are (`shaders/cel.wesl`). The water builds its
//! own cel material (`plugins::water`); the markers, built in code, keep
//! the standard light. A worn piece's materials are then turned to the
//! colour its item is made in, and a body's to its look's (`Dye`).

use bevy::{
    pbr::{ExtendedMaterial, MaterialExtension},
    platform::collections::HashMap,
    prelude::*,
    render::render_resource::AsBindGroup,
    shader::ShaderRef,
};

pub struct CelPlugin;

impl Plugin for CelPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<CelMaterial>::default())
            .init_resource::<CelMaterials>()
            .init_resource::<Dyed>()
            .add_systems(Update, (swap_materials, dye).chain());
    }
}

pub type CelMaterial = ExtendedMaterial<StandardMaterial, Cel>;

/// The cel light over a standard material: its fragment stage only, and
/// the land's horizons it reads its shade from
/// (`plugins::horizon::HorizonCells`).
#[derive(Asset, AsBindGroup, TypePath, Debug, Clone, Default)]
pub struct Cel {
    #[texture(100, dimension = "2d_array", sample_type = "float", filterable = false)]
    horizon: Handle<Image>,
}

impl MaterialExtension for Cel {
    fn fragment_shader() -> ShaderRef {
        "shaders/cel_material.wesl".into()
    }
}

/// Each glTF material's cel counterpart, so every actor wearing a material
/// shares one.
#[derive(Resource, Default)]
struct CelMaterials(HashMap<AssetId<StandardMaterial>, Handle<CelMaterial>>);

/// A glTF's materials are the ones with a path (`actors/x.glb#Material0`).
/// Every standard material is looked at each frame, not only when added, so
/// one whose asset had not loaded when its mesh spawned is swapped once it
/// has.
fn swap_materials(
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
                let handle = cel.add(CelMaterial { base: base.clone(), extension: Cel { horizon: horizon.0.clone() } });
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
struct Undyed(Handle<CelMaterial>);

/// Each cel material in each colour it has been dyed, by the colour's
/// bits, so every mesh of a material in one colour shares one.
#[derive(Resource, Default)]
struct Dyed(HashMap<(AssetId<CelMaterial>, [u32; 3]), Handle<CelMaterial>>);

/// Turns each mesh given a dye to its colour, once it has its cel
/// material.
fn dye(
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
                painted.base.base_color = Color::linear_rgb(rgb[0], rgb[1], rgb[2]);
                let handle = cel.add(painted);
                dyed.0.insert(key, handle.clone());
                handle
            }
        };
        commands.entity(entity).insert((Undyed(came.clone()), MeshMaterial3d(handle)));
    }
}
