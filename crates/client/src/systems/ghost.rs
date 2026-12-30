//! What is drawn see-through: each mesh under a thing that is a [`Ghost`]
//! wears its own copy of its material, made what that ghost is drawn in, and
//! wears the shared one again once the thing is a ghost no more. A lurker is
//! one, and so is what is not built yet (`systems::raising`). The client holds
//! a lurker only where its player may see it: its own, an ally's, a foe's
//! within its reach. The server keeps every other from it.

use bevy::{light::NotShadowCaster, prelude::*};
use common_bevy::components::{status::Status, Actor};

use crate::plugins::cel::CelMaterial;
use crate::systems::struck::Flashing;

/// A thing drawn as a ghost, and as which: every mesh under it, as they come.
#[derive(Clone, Component, Copy, Debug, Eq, PartialEq)]
pub enum Ghost {
    /// A body hiding, in its own colours.
    Lurker,
    /// What would stand here were it built: pale and cool, and the ground
    /// clear through it.
    Planned,
    /// What is being built here: nearly its own colours, warm and close to
    /// solid.
    Rising,
}

impl Ghost {
    /// How much of it shows, what its colours are drawn by, and the light it
    /// has of its own.
    fn look(self) -> (f32, [f32; 3], [f32; 3]) {
        match self {
            Ghost::Lurker => (0.35, [1.0; 3], [0.0; 3]),
            Ghost::Planned => (0.38, [0.35, 0.60, 0.85], [0.10, 0.30, 0.55]),
            Ghost::Rising => (0.62, [1.0, 0.92, 0.75], [0.22, 0.15, 0.05]),
        }
    }

    /// `shared` as this ghost wears it.
    fn worn(self, shared: &CelMaterial) -> CelMaterial {
        let (shows, tint, glow) = self.look();
        let mut own = shared.clone();
        let colour = own.base.base_color.to_linear();
        own.base.base_color = Color::LinearRgba(LinearRgba::new(colour.red * tint[0], colour.green * tint[1], colour.blue * tint[2], shows));
        if glow != [0.0; 3] {
            own.base.emissive = LinearRgba::rgb(glow[0], glow[1], glow[2]);
        }
        own.base.alpha_mode = AlphaMode::Blend;
        own
    }
}

/// A mesh of a ghost: the material it shares, to wear again after, and which
/// ghost's copy of that it wears.
#[derive(Component)]
pub struct Ghosted(Handle<CelMaterial>, Ghost);

/// Has each body that hides be a ghost, and one that no longer does be none.
pub fn lurk(mut commands: Commands, bodies: Query<(Entity, Option<&Status>, Has<Ghost>), With<Actor>>) {
    for (body, status, ghost) in &bodies {
        match (status.is_some_and(Status::is_lurking), ghost) {
            (true, false) => drop(commands.entity(body).insert(Ghost::Lurker)),
            (false, true) => drop(commands.entity(body).remove::<Ghost>()),
            _ => {}
        }
    }
}

/// Draws what is a ghost as one, its meshes as they come, and each mesh whose
/// thing is one no more as it was. A flash wears its own copy of what
/// a mesh wore as it began, and puts that back as it fades: a mesh
/// flashing is left until it has.
pub fn ghost(
    mut commands: Commands,
    ghosts: Query<(Entity, &Ghost)>,
    (children, parents): (Query<&Children>, Query<&ChildOf>),
    meshes: Query<(&MeshMaterial3d<CelMaterial>, Option<&Ghosted>, Has<Flashing>)>,
    ghosted: Query<(Entity, &Ghosted), Without<Flashing>>,
    mut materials: ResMut<Assets<CelMaterial>>,
) {
    for (body, &ghost) in &ghosts {
        for mesh in std::iter::once(body).chain(children.iter_descendants(body)) {
            let Ok((worn, ghosted, flashing)) = meshes.get(mesh) else { continue };
            if flashing || ghosted.is_some_and(|Ghosted(_, worn)| *worn == ghost) {
                continue;
            }
            let shared = ghosted.map_or(&worn.0, |Ghosted(shared, _)| shared);
            let Some(own) = materials.get(shared).map(|shared| ghost.worn(shared)) else { continue };
            let own = materials.add(own);
            commands.entity(mesh).insert((Ghosted(shared.clone(), ghost), MeshMaterial3d(own)));
            if ghost != Ghost::Lurker {
                commands.entity(mesh).insert(NotShadowCaster);
            }
        }
    }
    for (mesh, Ghosted(shared, was)) in &ghosted {
        if ghosts.contains(mesh) || parents.iter_ancestors(mesh).any(|over| ghosts.contains(over)) {
            continue;
        }
        commands.entity(mesh).remove::<Ghosted>().insert(MeshMaterial3d(shared.clone()));
        if *was != Ghost::Lurker {
            commands.entity(mesh).remove::<NotShadowCaster>();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use common_bevy::components::status::Timed;

    #[test]
    fn a_lurker_is_drawn_see_through_until_its_lurk_ends() {
        let mut world = World::new();
        world.init_resource::<Assets<CelMaterial>>();
        let shared = world.resource_mut::<Assets<CelMaterial>>().add(CelMaterial::default());
        let lurking = Status { lurk: Some(Timed { pace: 1.0, remaining: 5.0 }), ..default() };
        let body = world.spawn((Actor, lurking)).id();
        let mesh = world.spawn((MeshMaterial3d(shared.clone()), ChildOf(body))).id();
        let standing = world.spawn(Actor).id();
        let plain = world.spawn((MeshMaterial3d(shared.clone()), ChildOf(standing))).id();

        world.run_system_once(lurk).unwrap();
        world.run_system_once(ghost).unwrap();
        let worn = world.get::<MeshMaterial3d<CelMaterial>>(mesh).unwrap().0.clone();
        let look = world.resource::<Assets<CelMaterial>>().get(&worn).unwrap().base.clone();
        assert!(worn != shared && look.base_color.alpha() < 1.0 && look.alpha_mode == AlphaMode::Blend, "the lurker shows through");
        assert_eq!(world.get::<MeshMaterial3d<CelMaterial>>(plain).unwrap().0, shared, "one not lurking is drawn as it was");

        world.get_mut::<Status>(body).unwrap().lurk = None;
        world.run_system_once(lurk).unwrap();
        world.run_system_once(ghost).unwrap();
        assert_eq!(world.get::<MeshMaterial3d<CelMaterial>>(mesh).unwrap().0, shared, "its lurk over, it wears its own again");
        assert!(world.get::<Ghost>(body).is_none());
    }

    /// What is planned is fainter than what is being built, and one that
    /// comes to be built is drawn so, from the material it shared and not from
    /// the ghost before; solid at last, it casts a shadow again.
    #[test]
    fn what_is_built_goes_from_ghost_to_ghost_to_solid() {
        let mut world = World::new();
        world.init_resource::<Assets<CelMaterial>>();
        let shared = world.resource_mut::<Assets<CelMaterial>>().add(CelMaterial::default());
        let thing = world.spawn((Ghost::Planned, MeshMaterial3d(shared.clone()))).id();
        let look = |world: &World| {
            let worn = &world.get::<MeshMaterial3d<CelMaterial>>(thing).unwrap().0;
            world.resource::<Assets<CelMaterial>>().get(worn).unwrap().base.clone()
        };
        world.run_system_once(ghost).unwrap();
        let planned = look(&world);
        world.entity_mut(thing).insert(Ghost::Rising);
        world.run_system_once(ghost).unwrap();
        let rising = look(&world);
        assert!(planned.base_color.alpha() < rising.base_color.alpha() && rising.base_color.alpha() < 1.0);
        assert_eq!(rising.base_color.to_linear().red, Ghost::Rising.look().1[0], "from its own colours");
        assert!(world.get::<NotShadowCaster>(thing).is_some());
        world.entity_mut(thing).remove::<Ghost>();
        world.run_system_once(ghost).unwrap();
        assert_eq!(world.get::<MeshMaterial3d<CelMaterial>>(thing).unwrap().0, shared);
        assert!(world.get::<NotShadowCaster>(thing).is_none());
    }
}
