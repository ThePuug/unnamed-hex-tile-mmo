//! A body on four legs, as it turns. Its position is a little behind its
//! nose (`common::body::NOSE`), and its trunk is drawn trailing from there
//! as the physics has it trail (`movement::trailed`), so its hind legs are
//! seen where they hold it up: the head goes the way the actor faces, the
//! hind end comes after, and the back, the neck and the head take up what
//! lies between, each as far as the rig lets it bend. On a slope it is
//! tilted, each end on the ground under it. A clip is played as it is made,
//! and all of this is laid over it.

use std::collections::{HashMap, HashSet};

use bevy::{gltf::GltfNode, prelude::*};

use common_bevy::{
    components::{
        behind::is_long,
        entity_type::{actor::ActorIdentity, EntityType},
        heading::Heading,
        position::VisualPosition,
        status::Status,
        AirTime,
    },
    resources::map::Map,
    settings::Settings,
    systems::movement::{short_way, support_y_from},
};

use crate::{components::Lies, resources::RenderOrigin, systems::{actor::{actor_name, eased}, animator::Rig, equipment::{rig, Worn}, mount::Mount}};

/// The joints that bend, from the trunk to the head.
const JOINTS: [&str; 3] = ["spine1", "neck", "head"];

/// What a body's file says of its rig, on its root: how far each of
/// [`JOINTS`] turns to a side, in degrees (animgen's `export.turns`).
#[derive(serde::Deserialize)]
struct Declared {
    turns: HashMap<String, f32>,
}

/// Exponential decay constant of the easing of the pace a trunk is said to
/// come round at: a heading steps by a bearing at a time, and feet do not.
const PACE_EASE: f32 = 8.0;

/// Exponential decay constant of the tilt's easing: the ground turns at once
/// from one slope to the next, and a body does not.
const TILT_EASE: f32 = 10.0;

/// The steepest a body lies, a height to a distance: past it the two ends
/// stand on two sides of a ledge, and no slope is between them.
const STEEPEST: f32 = 1.0;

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
    /// How far it lies off the way the actor faces, in radians to its left,
    /// eased as that is.
    off: f32,
    /// The bearing it lay along when last drawn, in radians to the left.
    lay: Option<f32>,
    /// How fast it comes round, in radians a second to its left.
    pace: f32,
    /// How far its nose is up, in radians.
    tilt: f32,
    /// Each joint as its clip had it, while a bend is laid over that.
    clip: [Option<Quat>; 3],
}

impl Trunk {
    /// How fast it comes round, in radians a second to its left.
    pub fn pace(&self) -> f32 {
        self.pace
    }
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
        // One longer than a tile lies as `systems::spine` has it
        let Some(frame) = common::body::frame(stem).filter(|frame| !is_long(frame.rear)) else { continue };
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
        let Some(mut rest) = node(stem) else { continue };
        rest.translation.z += frame.reach - common::body::NOSE;
        commands.entity(body).insert(Trunk {
            actor,
            root,
            rest,
            joints: [back, neck, head],
            bends: [at_back, at_neck, at_head].map(f32::to_radians),
            length: frame.hips,
            off: 0.0,
            lay: None,
            pace: 0.0,
            tilt: 0.0,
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
    actors: Query<(Option<&AirTime>, Option<&EntityType>, Option<&Status>, Option<&Heading>, Option<&Lies>)>,
    parents: Query<&ChildOf>,
    map: Res<Map>,
    origin: Res<RenderOrigin>,
    settings: Res<Settings>,
    time: Res<Time>,
) {
    for mut trunk in &mut trunks {
        let Ok(&actor) = transforms.get(trunk.actor) else { continue };
        let facing = actor.rotation.to_euler(EulerRot::YXZ).0;
        let most: f32 = trunk.bends.iter().sum();
        let (air, typ, status, heading, lies) = actors.get(trunk.actor).unwrap_or_default();
        // The physics turns by a bearing at a time, the facing and the trunk
        // alike, and what is drawn of either goes through that as one.
        let off = heading.zip(lies.and_then(|lies| lies.0)).map_or(0.0, |(heading, lies)| short_way(lies - heading.radians()));
        trunk.off += (off - trunk.off) * eased(Status::turn_pace_of(status, &settings), time.delta_secs());
        let bearing = facing - trunk.off;
        if time.delta_secs() > 0.0 {
            let pace = short_way(bearing - trunk.lay.unwrap_or(bearing)) / time.delta_secs();
            trunk.pace += (pace - trunk.pace) * (1.0 - (-PACE_EASE * time.delta_secs()).exp());
        }
        trunk.lay = Some(bearing);

        // In the air it lies level.
        let draft = ActorIdentity::draft_of(typ, status);
        let held = |at: Vec3| map.stood(origin.tile_at(&map, at)).map(|floor| support_y_from(origin.tile(), at.xz(), floor, draft, &map));
        let hips = actor.translation + Quat::from_rotation_y(bearing) * Vec3::Z * trunk.length;
        let tilt = air.is_none_or(|air| air.step.held_up())
            .then(|| Some(tilted(actor.translation.y, held(hips)?, trunk.length))).flatten().unwrap_or(0.0);
        trunk.tilt += (tilt - trunk.tilt) * (1.0 - (-TILT_EASE * time.delta_secs()).exp());

        let off = trunk.off;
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

    /// Every body on four legs no longer than a tile says how far it bends, how far ahead its nose
    /// is, and how far a cycle of its steps turns it.
    #[test]
    fn every_body_on_four_legs_has_a_trunk() {
        for &(stem, _) in common::body::FRAMES.iter().filter(|(stem, _)| common::body::frame(stem).is_some_and(|frame| !is_long(frame.rear))) {
            let file = std::fs::read(format!("{}/../../assets/actors/{stem}-basic.glb", env!("CARGO_MANIFEST_DIR"))).unwrap();
            let length = u32::from_le_bytes(file[12..16].try_into().unwrap()) as usize;
            let json: serde_json::Value = serde_json::from_slice(&file[20..20 + length]).unwrap();
            let root = json["nodes"].as_array().unwrap().iter().find(|node| node["name"] == stem).unwrap();
            let said: Declared = serde_json::from_value(root["extras"].clone()).unwrap();
            assert!(JOINTS.iter().all(|&joint| said.turns[joint] > 0.0), "{stem} bends by {:?}", said.turns);
            assert!(root["extras"]["animgen"]["turn"]["turns"].as_f64().is_some_and(|turns| turns > 0.0), "{stem} has no steps to turn by");
            let frame = common::body::frame(stem).unwrap();
            assert!(frame.reach > common::body::NOSE, "{stem}'s nose is behind where it is held by");
            assert!(0.0 < frame.hips && frame.hips < frame.rear, "{stem} is laid out as {frame:?}");
            assert!((frame.bends - said.turns.values().sum::<f32>().to_radians()).abs() < 1e-4, "{stem} bends in the physics by {}", frame.bends);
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
        app.add_plugins(MinimalPlugins).insert_resource(Map::new(qrz::Map::new(1.0, 0.8))).init_resource::<RenderOrigin>().init_resource::<Settings>();
        let world = app.world_mut();
        let heading = Heading::from_degrees(-30.0);
        let facing = -short_way(heading.radians());
        let poses = [(0.3, 0.1), (-0.2, 0.4), (0.7, -0.3), (0.2, 0.2), (-0.5, 0.1)].map(|(x, z)| Quat::from_euler(EulerRot::XYZ, x, 0.0, z));
        let actor = world.spawn((Transform::from_rotation(Quat::from_rotation_y(facing)), heading, Lies(Some(0.0)))).id();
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
            actor, root, rest: Transform::IDENTITY, joints, bends, length: 1.3, off: facing, lay: None, pace: 0.0, tilt: 0.0, clip: [None; 3],
        });
        let lies = |world: &World, upto: usize| {
            chain[..=upto].iter().fold(world.get::<Transform>(actor).unwrap().rotation, |above, &e| above * world.get::<Transform>(e).unwrap().rotation)
        };
        let straight = lies(world, 5);
        use bevy::ecs::system::RunSystemOnce;
        world.run_system_once(bend).unwrap();
        assert!(lies(world, 0).angle_between(Quat::IDENTITY) < 1e-3, "its trunk lies as the physics has it");
        assert!(lies(world, 0).angle_between(Quat::from_rotation_y(facing)) > 0.4, "the trunk trails");
        assert!(lies(world, 5).angle_between(straight) < 1e-3, "the head does not");
        world.run_system_once(unbend).unwrap();
        for (joint, pose) in joints.iter().zip([poses[1], poses[3], poses[4]]) {
            assert!(world.get::<Transform>(*joint).unwrap().rotation.angle_between(pose) < 1e-3);
        }
    }

    /// A rider over ledges, its hind legs holding it up past many an edge,
    /// is replayed from each of its inputs the server has closed to the same
    /// place, to the bit, its trunk lying the same way.
    #[test]
    fn a_rider_is_replayed_the_same_from_every_input_closed() {
        use common_bevy::{
            components::{entity_type::{actor::{ActorImpl, Approach, Origin, Resilience}, decorator::Decorator}, keybits::*, position::Position, Air, Turn},
            message::Event,
            resources::{Piece, Queued},
            systems::{bodies::Shut, movement::{hangs, MOVEMENT_SPEED}},
        };
        use qrz::Qrz;
        use std::collections::VecDeque;

        let map = Map::new(qrz::Map::new(common::grid::HEX_RADIUS, common::grid::RISE));
        for (q, r) in (-60i32..=60).flat_map(|q| (-60i32..=60).map(move |r| (q, r))) {
            let drawn = (q * q * 31 + r * r * 17 + q * r * 7 + q * 3 + r * 5).rem_euclid(97);
            map.insert(Qrz { q, r, z: [0, 1, 3, 0, 3, 2][drawn as usize % 6] }, EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false }));
        }
        let settings = Settings::default();
        let typ = EntityType::Actor(ActorImpl::new(Origin::Evolved, Approach::Direct, Resilience::Vital, ActorIdentity::Player(default())));
        let riding = Status { mounted: true, ..default() };
        let run = |queue: &VecDeque<Queued>, (position, turn, air): (Position, Turn, Air)| {
            let (out, _) = crate::systems::movement::replayed(queue, position, turn, air, MOVEMENT_SPEED, Some(&typ), &map, &settings);
            (out.position, Turn { heading: out.heading, since_step_ms: out.since_step_ms, trunk: out.trunk }, out.airtime)
        };
        let (mut hung, mut bent) = (0, 0);
        for walk in 0..24usize {
            let turn = Turn { heading: Heading::from_slot(walk as u8), ..default() };
            let start = (Position::at_tile(map.get_by_qr(walk as i32 % 5 - 2, walk as i32 % 7 - 3).unwrap().0 + Qrz::Z), turn, Air::Grounded);
            let input = |seq: usize| {
                let keys = [KB_FORWARD, KB_FORWARD | KB_RIGHT, KB_FORWARD | KB_JUMP, KB_BACK, KB_FORWARD | KB_LEFT, KB_BACK | KB_LEFT, KB_RIGHT][(seq * 3 + walk) % 7];
                // A press in the air would have it off its horse
                let keys = if seq % 7 == 0 { keys } else { keys & !KB_JUMP };
                let sent = [50, 47, 63].map(|dt| Piece { dt, shut: Shut::NONE }).to_vec();
                Queued { sent, under: Some(riding), ..Queued::next(Event::Input { ent: Entity::PLACEHOLDER, key_bits: keys.into(), dt: 16, seq: seq as u8 }) }
            };
            let queue: VecDeque<Queued> = (0..40).rev().map(input).collect();
            let whole = run(&queue, start);
            let mut closed = start;
            for seq in 0..40 {
                closed = run(&[input(seq)].into(), closed);
                let (position, turn, air) = closed;
                hung += (air.held_up() && hangs(position, turn.trunk, ActorIdentity::frame_of(Some(&typ), Some(&riding)), f32::INFINITY, &map)) as u32;
                bent += (short_way(turn.heading.radians() - turn.trunk).abs() > 0.05) as u32;
                let open: VecDeque<Queued> = (seq + 1..40).rev().map(input).collect();
                if !open.is_empty() {
                    assert_eq!(run(&open, closed), whole, "walk {walk}, from input {seq}");
                }
            }
            assert_eq!(closed, whole, "walk {walk}");
        }
        assert!(hung > 3 && bent > 100, "it hung {hung} times and was bent {bent}");
    }
}
