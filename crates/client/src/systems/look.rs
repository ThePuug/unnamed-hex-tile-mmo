//! Draws an actor's look on it: the colours of its body and its hair, and
//! how far each of their morph targets stands. The hair itself is dressed
//! as what an actor wears is (`equipment::dress`). Every mesh and every
//! target answers to its name alone, so a piece takes of the look what it
//! has a target or a material for, and one that has none is as it is.

use bevy::{gltf::GltfMaterialName, mesh::morph::MorphWeights, prelude::*};

use common_bevy::components::look::Look;

use crate::plugins::cel::Dye;

/// The look of the actor `part` is of: the nearest over it that has one.
fn look_of<'a>(part: Entity, looks: &'a Query<&Look>, parents: &Query<&ChildOf>) -> Option<&'a Look> {
    parents.iter_ancestors(part).find_map(|above| looks.get(above).ok())
}

/// Gives each mesh under an actor the colour its look says of the mesh's
/// material, as the mesh spawns and as the look changes; one the look
/// says nothing of keeps its own.
pub fn paint(
    mut commands: Commands,
    looks: Query<&Look>,
    changed: Query<Entity, Changed<Look>>,
    spawned: Query<Entity, Added<GltfMaterialName>>,
    materials: Query<&GltfMaterialName>,
    children: Query<&Children>,
    parents: Query<&ChildOf>,
) {
    let mut paint = |mesh: Entity, look: &Look| {
        if let Some(rgb) = materials.get(mesh).ok().and_then(|name| look.colour(name)) {
            commands.entity(mesh).insert(Dye(rgb));
        }
    };
    for actor in &changed {
        let Ok(look) = looks.get(actor) else { continue };
        children.iter_descendants(actor).for_each(|part| paint(part, look));
    }
    for mesh in &spawned {
        if let Some(look) = look_of(mesh, &looks, &parents) {
            paint(mesh, look);
        }
    }
}

/// Stands each morph target under an actor where its look has it, as its
/// mesh spawns and as the look changes.
pub fn shape(
    looks: Query<&Look>,
    changed: Query<Entity, Changed<Look>>,
    meshes: Res<Assets<Mesh>>,
    mut weights: Query<(Entity, &mut MorphWeights)>,
    children: Query<&Children>,
    parents: Query<&ChildOf>,
) {
    let shaped: Vec<(Entity, Look)> = weights
        .iter_mut()
        .filter(|(_, weights)| weights.is_added())
        .filter_map(|(node, _)| Some((node, *look_of(node, &looks, &parents)?)))
        .chain(changed.iter().filter_map(|actor| Some((actor, *looks.get(actor).ok()?))).flat_map(|(actor, look)| children.iter_descendants(actor).map(move |part| (part, look))))
        .collect();
    for (node, look) in shaped {
        let Ok((_, mut weights)) = weights.get_mut(node) else { continue };
        let Some(mesh) = weights.first_mesh().and_then(|mesh| meshes.get(mesh)) else { continue };
        let Some(names) = mesh.morph_target_names() else { continue };
        let stood: Vec<f32> = names.iter().map(|name| look.weight(name)).collect();
        for (weight, stood) in weights.weights_mut().iter_mut().zip(stood) {
            *weight = stood;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::{asset::RenderAssetUsages, ecs::system::RunSystemOnce, mesh::PrimitiveTopology};
    use common_bevy::components::look::{People, STEPS};

    /// A mesh stands where its actor's look has it from the first, and
    /// again as the look changes; a target the look does not name stays
    /// where it was modelled.
    #[test]
    fn a_target_follows_the_look_by_its_name() {
        let slider = People::default().declared().sliders[0].morph;
        let mut world = World::new();
        let mut meshes = Assets::<Mesh>::default();
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
        mesh.set_morph_target_names(vec!["no one's".into(), slider.into()]);
        let mesh = meshes.add(mesh);
        world.insert_resource(meshes);
        let mut look = Look::plain(People::default());
        look.slides[0] = STEPS;
        let actor = world.spawn(look).id();
        let rig = world.spawn(ChildOf(actor)).id();
        let node = world.spawn((ChildOf(rig), MorphWeights::new(vec![0.0; 2], Some(mesh)).unwrap())).id();
        world.run_system_once(shape).unwrap();
        assert_eq!(world.get::<MorphWeights>(node).unwrap().weights(), &[0.0, 1.0]);
        world.get_mut::<Look>(actor).unwrap().slides[0] = -STEPS;
        world.run_system_once(shape).unwrap();
        assert_eq!(world.get::<MorphWeights>(node).unwrap().weights(), &[0.0, -1.0]);
    }
}
