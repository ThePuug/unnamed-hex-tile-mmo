//! Finishes what scenes bring: each mesh is given its colours and the cel
//! light, a flash or a ghost is laid on it, and a worn piece is hung from
//! its wearer's rig. All of it in `SpawnScene`, once Bevy's spawner has put
//! the frame's scenes in the world, so a mesh is finished before it is
//! first drawn. A scene is taken away in `Update` or before, and is gone by
//! then: nothing here meets a mesh about to go, and a write to one that is
//! gone is a mistake and panics.

use bevy::{app::SceneSpawnerSystems, prelude::*};

use crate::{
    plugins::cel,
    systems::{closeup, equipment, ghost, hiding, look, struck},
};

pub fn plugin(app: &mut App) {
    app.add_systems(
        SpawnScene,
        (
            // A mesh is dyed by what its colour is said to be, over its cel
            // material. A flash and a ghost put back the material they
            // found, for good, so it is dyed by then
            ((equipment::dye, look::paint, cel::swap_materials), cel::dye, struck::flash, ghost::lurk, ghost::ghost).chain(),
            // What a piece covers is read before it is bound, and hidden after
            (hiding::parse_extras, equipment::bind_worn, hiding::hide_under).chain(),
            look::shape,
            closeup::stage_layers,
        )
            .after(SceneSpawnerSystems::WorldInstanceSpawn),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::{
        gltf::GltfMaterialName,
        world_serialization::{WorldAsset, WorldAssetRoot, WorldSerializationPlugin},
    };
    use common_bevy::components::{
        look::{Look, People},
        status::{Status, Timed},
        Actor,
    };

    use crate::plugins::cel::{CelMaterial, CelMaterials, Dyed};

    /// What the next frame takes away in its `Update`.
    #[derive(Default, Resource)]
    struct Goes(Option<Entity>);

    /// The material a body's skin is named in its file.
    const SKIN: &str = "look-skin";

    fn lurking() -> Status {
        Status { lurk: Some(Timed { pace: 1.0, remaining: 5.0 }), ..default() }
    }

    /// An app that finishes scenes as the client does, and a scene of one
    /// mesh in its file's skin.
    fn app() -> (App, Handle<WorldAsset>) {
        let mut app = App::new();
        let take_away = |mut commands: Commands, mut goes: ResMut<Goes>| {
            if let Some(gone) = goes.0.take() {
                commands.entity(gone).despawn();
            }
        };
        // Were the two in one schedule, the despawn would be applied just
        // before what is laid on the scene
        app.init_resource::<Goes>().add_systems(Update, take_away.before_ignore_deferred(look::paint));
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), WorldSerializationPlugin, plugin))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_asset::<CelMaterial>()
            .init_resource::<CelMaterials>()
            .init_resource::<Dyed>()
            .init_resource::<hiding::HiddenMeshes>()
            .insert_resource(crate::plugins::horizon::HorizonCells(Handle::default()))
            .register_type::<MeshMaterial3d<StandardMaterial>>()
            .register_type::<GltfMaterialName>();
        let world = app.world_mut();
        let material: Handle<StandardMaterial> = world.resource::<AssetServer>().load("none.glb#Material0");
        world.resource_mut::<Assets<StandardMaterial>>().insert(material.id(), StandardMaterial::default()).unwrap();
        let mut scene = World::new();
        scene.spawn((MeshMaterial3d(material), GltfMaterialName(SKIN.into())));
        let scene = world.resource_mut::<Assets<WorldAsset>>().add(WorldAsset::new(scene));
        (app, scene)
    }

    /// How many meshes wear the material their file gave them, and how many
    /// the cel light.
    fn worn(app: &mut App) -> (usize, usize) {
        let world = app.world_mut();
        let came = world.query::<&MeshMaterial3d<StandardMaterial>>().iter(world).count();
        (came, world.query::<&MeshMaterial3d<CelMaterial>>().iter(world).count())
    }

    #[test]
    fn a_mesh_is_finished_in_the_frame_it_spawns() {
        let (mut app, scene) = app();
        app.world_mut().spawn(WorldAssetRoot(scene));
        app.update();
        assert_eq!(worn(&mut app), (0, 1));
    }

    /// One met lurking is a ghost of its own colours, and wears them when
    /// its lurk ends.
    #[test]
    fn a_ghost_from_its_first_frame_keeps_its_colours() {
        let (mut app, scene) = app();
        let look = Look::plain(People::default());
        let [red, green, blue] = look.colour(SKIN).expect("a skin");
        let body = app.world_mut().spawn((Actor, look, lurking(), WorldAssetRoot(scene))).id();
        let drawn = |app: &mut App| {
            app.update();
            let world = app.world_mut();
            let worn = world.query::<&MeshMaterial3d<CelMaterial>>().single(world).unwrap().0.clone();
            world.resource::<Assets<CelMaterial>>().get(&worn).unwrap().base.base_color.to_linear()
        };
        let ghost = drawn(&mut app);
        assert!((ghost.red, ghost.green, ghost.blue) == (red, green, blue) && ghost.alpha < 1.0, "{ghost:?}");
        app.world_mut().entity_mut(body).insert(Status::default());
        assert_eq!(drawn(&mut app), LinearRgba::rgb(red, green, blue));
    }

    /// The frame its meshes come in, the next, or the one its ghost begins
    /// or ends in: a scene goes in any of them, and nothing is laid on it.
    #[test]
    fn a_scene_may_be_taken_away_in_any_frame() {
        let (mut app, scene) = app();
        for frames in 0..4 {
            for (before, after) in [(default(), default()), (default(), lurking()), (lurking(), default())] {
                let body = app.world_mut().spawn((Actor, Look::plain(People::default()), before, WorldAssetRoot(scene.clone()))).id();
                (0..frames).for_each(|_| app.update());
                app.world_mut().entity_mut(body).insert(after);
                app.world_mut().resource_mut::<Goes>().0 = Some(body);
                app.update();
                app.update();
                assert_eq!(worn(&mut app), (0, 0), "{frames} frames in");
            }
        }
    }
}
