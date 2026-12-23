//! A body on four legs, as it turns. Its position is a little behind its
//! nose (`common::body::NOSE`), and its trunk is drawn trailing from there:
//! the head goes the way the actor faces, the hind end comes after as the
//! body covers ground, and the back, the neck and the head take up what lies
//! between, each as far as the rig lets it bend. Turned on the spot the
//! trunk comes round once they are bent as far as they go. On a slope it is
//! tilted, each end on the ground under it. A clip is played as it is made,
//! and all of this is laid over it.

use std::{collections::{HashMap, HashSet}, f32::consts::{PI, TAU}};

use bevy::{gltf::GltfNode, prelude::*};

use common_bevy::{
    components::{
        entity_type::{actor::ActorIdentity, EntityType},
        position::VisualPosition,
        status::Status,
        AirTime,
    },
    resources::map::Map,
    systems::movement::support_y_from,
};

use crate::{resources::RenderOrigin, systems::{actor::actor_name, animator::Rig, equipment::{rig, Worn}, mount::Mount}};

/// The joints that bend, from the trunk to the head.
const JOINTS: [&str; 3] = ["spine1", "neck", "head"];

/// What a body's file says of its rig, on its root: how far each of
/// [`JOINTS`] turns to a side, in degrees (animgen's `export.turns`).
#[derive(serde::Deserialize)]
struct Declared {
    turns: HashMap<String, f32>,
}

/// How fast the trunk of a body that stands comes round, in radians a
/// second.
const COMES_ROUND: f32 = 0.5;

/// Exponential decay constant of the easing of the pace a trunk is said to
/// come round at: a heading steps by a bearing at a time, and feet do not.
const PACE_EASE: f32 = 8.0;

/// Exponential decay constant of the tilt's easing: the ground turns at once
/// from one slope to the next, and a body does not.
const TILT_EASE: f32 = 10.0;

/// The steepest a body lies, a height to a distance: past it the two ends
/// stand on two sides of a ledge, and no slope is between them.
const STEEPEST: f32 = 1.0;

/// Further than a body goes in a frame, in world units: it was put there.
const PUT: f32 = 2.0;

/// The trunk of a body on four legs, on the entity its scene hangs from.
#[derive(Component)]
pub struct Trunk {
    /// The actor whose position and facing it follows: itself, or its rider.
    actor: Entity,
    /// The rig's root, and where it rests: its nose where the actor's is.
    root: Entity,
    rest: Transform,
    joints: [Entity; 3],
    /// How far each joint bends, in radians.
    bends: [f32; 3],
    /// How far behind the actor's position its hips are.
    length: f32,
    /// The bearing it lies along, once it has been drawn.
    bearing: Option<f32>,
    /// How fast it comes round, in radians a second to its left.
    pace: f32,
    /// How far its nose is up, in radians.
    tilt: f32,
    /// Where the actor last was.
    was: Vec3,
    /// Each joint as its clip had it, while a bend is laid over that.
    clip: [Option<Quat>; 3],
}

impl Trunk {
    /// How fast it comes round, in radians a second to its left.
    pub fn pace(&self) -> f32 {
        self.pace
    }
}

/// `angle` as the short way round.
fn short(angle: f32) -> f32 {
    (angle + PI).rem_euclid(TAU) - PI
}

/// The bearing a trunk comes to that lay along `bearing`, `length` long and
/// bending no more than `most`, as its body, facing `facing`, covers `moved`
/// in `dt` seconds, ahead or backing alike: drawn round by the ground it
/// covers, and coming round of itself.
fn follow(bearing: f32, facing: f32, moved: f32, length: f32, most: f32, dt: f32) -> f32 {
    let off = short(facing - bearing).clamp(-most, most);
    let drawn = off * (-moved / length).exp();
    facing - drawn.signum() * (drawn.abs() - COMES_ROUND * dt).max(0.0)
}

/// How far the nose of a body `length` long is up whose position stands at
/// the height `fore` and whose hips over the height `hind`.
fn tilted(fore: f32, hind: f32, length: f32) -> f32 {
    let slope = (fore - hind) / length;
    if slope.abs() > STEEPEST { 0.0 } else { slope.atan() }
}

/// Finds the rig of each body on four legs once its scene is in the world.
#[allow(clippy::type_complexity)]
pub fn find(
    mut commands: Commands,
    bodies: Query<(Entity, &Rig, Option<&EntityType>, Option<&ChildOf>), (With<Children>, Without<Trunk>)>,
    mounts: Query<&Mount>,
    actors: Query<(), With<VisualPosition>>,
    worn: Query<Entity, With<Worn>>,
    children: Query<&Children>,
    parents: Query<&ChildOf>,
    names: Query<&Name>,
    gltfs: Res<Assets<Gltf>>,
    nodes: Res<Assets<GltfNode>>,
) {
    for (body, file, typ, parent) in &bodies {
        let stem = typ.map_or(common_bevy::components::entity_type::actor::HORSE, |&typ| actor_name(typ));
        if !common::body::four_legged(stem) {
            continue;
        }
        // A horse in a wagon's pole stands where that has it.
        let Some(actor) = std::iter::once(body).chain(parent.map(ChildOf::parent)).find(|&e| actors.contains(e)) else { continue };
        if actor != body && !mounts.get(actor).is_ok_and(Mount::ridden) {
            continue;
        }
        let pieces: HashSet<Entity> = worn.iter().collect();
        let Some(root) = rig(body, stem, &children, &parents, &names, &pieces) else { continue };
        let joint = |of: &str| children.iter_descendants(root).find(|&e| names.get(e).is_ok_and(|name| name.as_str() == of));
        let [Some(back), Some(neck), Some(head)] = JOINTS.map(joint) else { continue };
        let Some(gltf) = gltfs.get(&file.0) else { continue };
        let node = |of: &str| gltf.named_nodes.get(of).and_then(|node| nodes.get(node));
        let declared = node(stem).and_then(|node| serde_json::from_str::<Declared>(&node.extras.as_ref()?.value).ok());
        let bends = JOINTS.map(|joint| declared.as_ref().and_then(|said| said.turns.get(joint)).copied());
        let [Some(at_back), Some(at_neck), Some(at_head)] = bends else {
            warn_once!("{stem}'s file does not say how far it bends; it is drawn stiff");
            continue;
        };
        let node = |of: &str| node(of).map(|node| node.transform);
        let (Some(mut rest), Some(hips), Some(reach)) = (node(stem), node("pelvis"), common::body::reach(stem)) else { continue };
        rest.translation.z += reach - common::body::NOSE;
        commands.entity(body).insert(Trunk {
            actor,
            root,
            rest,
            joints: [back, neck, head],
            bends: [at_back, at_neck, at_head].map(f32::to_radians),
            length: hips.translation.z + rest.translation.z,
            bearing: None,
            pace: 0.0,
            tilt: 0.0,
            was: Vec3::ZERO,
            clip: [None; 3],
        });
    }
}

/// Puts each joint back as its clip had it, before the clip goes on: one
/// that leaves a joint alone would find it bent already.
pub fn unbend(mut trunks: Query<&mut Trunk>, mut transforms: Query<&mut Transform>) {
    for mut trunk in &mut trunks {
        for k in 0..JOINTS.len() {
            if let (Some(clip), Ok(mut joint)) = (trunk.clip[k].take(), transforms.get_mut(trunk.joints[k])) {
                joint.rotation = clip;
            }
        }
    }
}

/// Lays each trunk along its bearing, and bends what joins it to the head.
#[allow(clippy::type_complexity)]
pub fn bend(
    mut trunks: Query<&mut Trunk>,
    mut transforms: Query<&mut Transform>,
    actors: Query<(Option<&AirTime>, Option<&EntityType>, Option<&Status>)>,
    parents: Query<&ChildOf>,
    map: Res<Map>,
    origin: Res<RenderOrigin>,
    time: Res<Time>,
) {
    for mut trunk in &mut trunks {
        let Ok(&actor) = transforms.get(trunk.actor) else { continue };
        let facing = actor.rotation.to_euler(EulerRot::YXZ).0;
        let most: f32 = trunk.bends.iter().sum();
        let moved = Some(actor.translation.xz().distance(trunk.was.xz())).filter(|&moved| moved < PUT).unwrap_or(0.0);
        let bearing = trunk.bearing.map_or(facing, |bearing| follow(bearing, facing, moved, trunk.length, most, time.delta_secs()));
        if time.delta_secs() > 0.0 {
            let pace = short(bearing - trunk.bearing.unwrap_or(bearing)) / time.delta_secs();
            trunk.pace += (pace - trunk.pace) * (1.0 - (-PACE_EASE * time.delta_secs()).exp());
        }
        (trunk.bearing, trunk.was) = (Some(bearing), actor.translation);

        // In the air it lies level.
        let (air, typ, status) = actors.get(trunk.actor).unwrap_or_default();
        let draft = ActorIdentity::draft_of(typ, status);
        let held = |at: Vec3| map.stood(origin.tile_at(&map, at)).map(|floor| support_y_from(origin.tile(), at.xz(), floor, draft, &map));
        let hips = actor.translation + Quat::from_rotation_y(bearing) * Vec3::Z * trunk.length;
        let tilt = air.is_none_or(|air| air.step.held_up())
            .then(|| Some(tilted(held(actor.translation)?, held(hips)?, trunk.length))).flatten().unwrap_or(0.0);
        trunk.tilt += (tilt - trunk.tilt) * (1.0 - (-TILT_EASE * time.delta_secs()).exp());

        let off = short(facing - bearing);
        let lies = Quat::from_rotation_y(-off) * Quat::from_rotation_x(trunk.tilt);
        if let Ok(mut root) = transforms.get_mut(trunk.root) {
            root.set_if_neq(Transform { translation: lies * trunk.rest.translation, rotation: lies * trunk.rest.rotation, ..trunk.rest });
        }
        if off.abs() < 1e-3 {
            continue;
        }
        for k in 0..JOINTS.len() {
            // The turn is about the upright, whatever way the joint lies.
            let above = parents.iter_ancestors(trunk.joints[k]).take_while(|&e| e != trunk.root)
                .filter_map(|e| transforms.get(e).ok())
                .fold(Quat::IDENTITY, |below, above| above.rotation * below);
            let turn = Quat::from_rotation_y(off * trunk.bends[k] / most);
            let Ok(mut joint) = transforms.get_mut(trunk.joints[k]) else { continue };
            trunk.clip[k] = Some(joint.rotation);
            joint.rotation = (above.inverse() * turn * above * joint.rotation).normalize();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every body on four legs says how far it bends, how far ahead its nose
    /// is, and how far a cycle of its steps turns it.
    #[test]
    fn every_body_on_four_legs_has_a_trunk() {
        for &stem in common::body::FOUR_LEGGED {
            let file = std::fs::read(format!("{}/../../assets/actors/{stem}-basic.glb", env!("CARGO_MANIFEST_DIR"))).unwrap();
            let length = u32::from_le_bytes(file[12..16].try_into().unwrap()) as usize;
            let json: serde_json::Value = serde_json::from_slice(&file[20..20 + length]).unwrap();
            let root = json["nodes"].as_array().unwrap().iter().find(|node| node["name"] == stem).unwrap();
            let said: Declared = serde_json::from_value(root["extras"].clone()).unwrap();
            assert!(JOINTS.iter().all(|&joint| said.turns[joint] > 0.0), "{stem} bends by {:?}", said.turns);
            assert!(root["extras"]["animgen"]["turn"]["turns"].as_f64().is_some_and(|turns| turns > 0.0), "{stem} has no steps to turn by");
            assert!(common::body::reach(stem).is_some_and(|reach| reach > common::body::NOSE), "{stem}'s nose is behind where it is held by");
        }
    }

    /// The nose is up where the hips stand lower, and a ledge between the two
    /// ends is no slope.
    #[test]
    fn a_trunk_lies_as_the_ground_does() {
        assert!(tilted(1.0, 0.4, 1.3) > 0.0 && tilted(0.4, 1.0, 1.3) < 0.0);
        assert_eq!((tilted(1.0, 1.0, 1.3), tilted(3.5, 0.0, 1.3)), (0.0, 0.0));
        let nose = Quat::from_rotation_x(tilted(1.0, 0.4, 1.3)) * Vec3::NEG_Z;
        assert!(nose.y > 0.0);
    }

    /// Bent, its head is turned as its clip has it on a body that lies the
    /// way the actor faces, while its trunk lies along its bearing; and the
    /// clip's own pose is there again before the clip goes on.
    #[test]
    fn a_bent_bodys_head_goes_the_way_it_faces() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).insert_resource(Map::new(qrz::Map::new(1.0, 0.8))).init_resource::<RenderOrigin>();
        let world = app.world_mut();
        let facing = 0.5;
        let poses = [(0.3, 0.1), (-0.2, 0.4), (0.7, -0.3), (0.2, 0.2), (-0.5, 0.1)].map(|(x, z)| Quat::from_euler(EulerRot::XYZ, x, 0.0, z));
        let actor = world.spawn(Transform::from_rotation(Quat::from_rotation_y(facing))).id();
        let root = world.spawn((Transform::IDENTITY, ChildOf(actor))).id();
        let mut chain = vec![root];
        for pose in poses {
            let above = *chain.last().unwrap();
            chain.push(world.spawn((Transform::from_rotation(pose), ChildOf(above))).id());
        }
        // Pelvis, spine1, spine2, neck, head
        let joints = [chain[2], chain[4], chain[5]];
        let bends = [6f32, 20.0, 15.0].map(f32::to_radians);
        world.entity_mut(actor).insert(Trunk {
            actor, root, rest: Transform::IDENTITY, joints, bends, length: 1.3, bearing: Some(0.0), pace: 0.0, tilt: 0.0, was: Vec3::ZERO, clip: [None; 3],
        });
        let lies = |world: &World, upto: usize| {
            chain[..=upto].iter().fold(world.get::<Transform>(actor).unwrap().rotation, |above, &e| above * world.get::<Transform>(e).unwrap().rotation)
        };
        let straight = lies(world, 5);
        use bevy::ecs::system::RunSystemOnce;
        world.run_system_once(bend).unwrap();
        assert!(lies(world, 0).angle_between(Quat::from_rotation_y(world.get::<Trunk>(actor).unwrap().bearing.unwrap())) < 1e-3);
        assert!(lies(world, 0).angle_between(Quat::from_rotation_y(facing)) > 0.4, "the trunk trails");
        assert!(lies(world, 5).angle_between(straight) < 1e-3, "the head does not");
        world.run_system_once(unbend).unwrap();
        for (joint, pose) in joints.iter().zip([poses[1], poses[3], poses[4]]) {
            assert!(world.get::<Transform>(*joint).unwrap().rotation.angle_between(pose) < 1e-3);
        }
    }

    /// It bends no further than it may, whichever way round it is turned; it
    /// lies straight once it has gone a few lengths, ahead or back, or stood
    /// a while; and it comes to the same however the frames fall.
    #[test]
    fn a_trunk_comes_after_its_head() {
        let (length, most) = (1.3, 41f32.to_radians());
        for facing in [-3.0, -1.0, 0.2, 2.0, 3.1] {
            let turned = follow(0.0, facing, 0.0, length, most, 0.0);
            assert!(short(facing - turned).abs() <= most + 1e-5, "{facing}: bent by {}", short(facing - turned));
            for (moved, dt) in [(6.0 * length, 0.0), (0.0, most / COMES_ROUND)] {
                assert!(short(facing - follow(0.0, facing, moved, length, most, dt)).abs() < 0.01);
            }
            for (moved, dt) in [(0.5, 0.0), (0.0, 0.1)] {
                let whole = follow(0.0, facing, moved, length, most, dt);
                let parts = (0..10).fold(0.0, |bearing, _| follow(bearing, facing, moved / 10.0, length, most, dt / 10.0));
                assert!(short(whole - parts).abs() < 1e-4);
            }
        }
    }
}
