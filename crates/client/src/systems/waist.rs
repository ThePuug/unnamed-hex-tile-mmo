//! The waist of a body on two legs. Its legs are turned to go the way it does
//! ([`Poise`]), and its chest is turned back from them over that, so the chest
//! and all it does go by where it faces. A clip is played as it is made, and the
//! turn is laid over it.

use std::collections::HashSet;

use bevy::prelude::*;
use common_bevy::components::{entity_type::EntityType, look::People};

use crate::systems::{actor::{actor_name, Poise}, equipment::{rig, Worn}, swing::TRUNK};

/// The joint an actor's chest turns on, and that as its clip had it while a turn
/// is laid over it.
#[derive(Component)]
pub struct Waist {
    joint: Entity,
    clip: Option<Quat>,
}

/// Finds the waist of each actor of a people once its scene is in the world.
#[allow(clippy::type_complexity)]
pub fn find(
    mut commands: Commands,
    bodies: Query<(Entity, &EntityType), (With<Poise>, With<Children>, Without<Waist>)>,
    worn: Query<Entity, With<Worn>>,
    children: Query<&Children>,
    parents: Query<&ChildOf>,
    names: Query<&Name>,
) {
    let mut bodies = bodies.iter().filter(|(_, typ)| matches!(typ, EntityType::Actor(_)) && People::of_body(actor_name(**typ)).is_some()).peekable();
    if bodies.peek().is_none() {
        return;
    }
    let pieces: HashSet<Entity> = worn.iter().collect();
    for (body, &typ) in bodies {
        let root = rig(body, actor_name(typ), &children, &parents, &names, &pieces);
        let joint = root.and_then(|root| children.iter_descendants(root).find(|&e| names.get(e).is_ok_and(|name| name.as_str() == TRUNK)));
        if let Some(joint) = joint {
            commands.entity(body).insert(Waist { joint, clip: None });
        }
    }
}

/// Puts each joint back as its clip had it, before the clip goes on.
pub fn unturn(mut waists: Query<&mut Waist>, mut joints: Query<&mut Transform>) {
    for mut waist in &mut waists {
        if waist.clip.is_none() {
            continue;
        }
        let (joint, clip) = (waist.joint, waist.clip.take());
        if let (Some(clip), Ok(mut joint)) = (clip, joints.get_mut(joint)) {
            joint.rotation = clip;
        }
    }
}

/// Turns each chest back as far as its body is turned under it, about the
/// upright, whatever way the joint lies.
pub fn turn(mut waists: Query<(Entity, &mut Waist, &Poise)>, mut joints: Query<&mut Transform>, parents: Query<&ChildOf>) {
    for (actor, mut waist, poise) in &mut waists {
        if poise.chest == 0.0 {
            continue;
        }
        let above = parents.iter_ancestors(waist.joint).take_while(|&e| e != actor)
            .filter_map(|e| joints.get(e).ok())
            .fold(Quat::IDENTITY, |below, above| above.rotation * below);
        let back = Quat::from_rotation_y(poise.chest);
        let Ok(mut joint) = joints.get_mut(waist.joint) else { continue };
        waist.clip = Some(joint.rotation);
        joint.rotation = (above.inverse() * back * above * joint.rotation).normalize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use common_bevy::components::heading::Heading;

    /// All the way through a turn of its legs, its chest and its head are where
    /// its clip has them on a body that is not turned at all; and the clip's own
    /// pose is there again before the clip goes on.
    #[test]
    fn a_chest_faces_ahead_however_the_legs_are_turned() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        let world = app.world_mut();
        let heading = Heading::from_degrees(105.0);
        let poses = [(0.1, 0.2), (-0.1, 0.1), (-0.3, 0.2), (0.4, -0.2)].map(|(x, z)| Quat::from_euler(EulerRot::XYZ, x, 0.3, z));
        let actor = world.spawn(Transform::from_rotation(heading.into())).id();
        let mut chain = vec![actor];
        for pose in poses {
            let above = *chain.last().unwrap();
            chain.push(world.spawn((Transform::from_rotation(pose), ChildOf(above))).id());
        }
        // The rig's root, the pelvis, the chest's joint and the head
        let (joint, head) = (chain[3], 4);
        world.entity_mut(actor).insert(Waist { joint, clip: None });
        let stands = |world: &World, upto: usize| chain[..=upto].iter().fold(Quat::IDENTITY, |above, &e| above * world.get::<Transform>(e).unwrap().rotation);
        let square = stands(world, head);
        for leans in [3, -3] {
            let mut poise = Poise::default();
            // Come to face its heading before it sets off
            for _ in 0..300 {
                poise.turned(heading, 0, true, 1.0, 1.0 / 60.0);
            }
            for tick in 0..120 {
                let drawn = poise.turned(heading, leans, true, 1.0, 1.0 / 60.0);
                world.get_mut::<Transform>(actor).unwrap().rotation = drawn;
                world.entity_mut(actor).insert(poise);
                world.run_system_once(turn).unwrap();
                assert!(stands(world, head).angle_between(square) < 2e-3, "{leans} {tick}");
                world.run_system_once(unturn).unwrap();
                assert!(world.get::<Transform>(joint).unwrap().rotation.angle_between(poses[2]) < 1e-4);
            }
            let legs = world.get::<Transform>(actor).unwrap().rotation;
            assert!(legs.angle_between(heading.turned(leans).into()) < 1e-3, "its legs go the way it does");
        }
    }

    /// One that rides or swims is turned whole, and its chest with it.
    #[test]
    fn off_its_feet_a_body_is_turned_whole() {
        let mut poise = Poise::default();
        for _ in 0..300 {
            poise.turned(Heading::NORTH, 3, false, 1.0, 1.0 / 60.0);
        }
        assert_eq!(poise.chest, 0.0);
    }
}
