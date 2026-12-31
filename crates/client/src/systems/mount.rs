//! A player's horse on the client: / asks the server to get on it or off
//! it, and an actor the server says is mounted (`Status::mounted`) is drawn
//! on one. The player's own goes by its replay (`movement::Predicted`):
//! opening a glider gets a rider off its horse, and so does a bouncer that
//! throws it, before the server's word of it comes, however soon the glide
//! ends. The horse's scene is a child of
//! the actor, the rider's rig hangs from its `socket.saddle` with its rest
//! pelvis on the socket's point, and the animator plays the horse's gaits
//! in the rider's place while the rider sits its `mounted` clip, which
//! lifts the hips so the seat lands on the saddle; a body without one holds
//! its idle.
//!
//! An actor on the road with a wagon (`Activity::Haul`) is drawn the same
//! way, but for where things stand: the wagon is where the actor is, the
//! horse ahead of it at the end of its pole, and the rider sits the
//! wagon's bench instead of the saddle.

use std::collections::HashSet;

use bevy::{gltf::GltfNode, prelude::*, world_serialization::WorldAssetRoot};

use common::mount::Kind;
use common_bevy::{
    components::{behaviour::PlayerControlled, entity_type::EntityType, heading::Heading, position::{Position, VisualPosition}, status::Status, Actor, AirTime},
    message::{Event, Try},
    resources::map::Map,
    systems::movement::surface_y_from,
};

use crate::{
    components::Animates,
    resources::RenderOrigin,
    systems::{
        actor::{actor_name, animate},
        animator::{Clip, Clips, Jumping, Rig},
        equipment::{rig, Worn},
    },
};

/// The key that gets on the horse, or off it.
pub const KEYCODE_MOUNT: KeyCode = KeyCode::Slash;

/// The key that changes the second mount for the other.
pub const KEYCODE_SECOND: KeyCode = KeyCode::KeyK;

/// The horse's GLB, the same body under every rider.
fn horse() -> String {
    "actors/horse-basic.glb".to_string()
}

/// The rider's joint that sits on the saddle.
const SEAT: &str = "pelvis";

/// The wagon a horse draws.
const WAGON: &str = "models/wagon.glb";

/// How far ahead of a wagon's middle the horse drawing it stands, past
/// the bed and the pole, and where the driver sits: how far ahead of
/// the middle, and how high, on the bed's floor. World units.
const DRAWN_AHEAD: f32 = 2.7;
const BENCH: (f32, f32) = (0.5, 0.57);

/// The horse under a mounted actor: its scene, a child of the actor, and
/// once the rider is seated on it, where.
#[derive(Component)]
pub struct Mount {
    horse: Entity,
    seated: Option<Seated>,
    /// The wagon the horse draws, where it draws one: the rider sits it.
    wagon: Option<Entity>,
}

/// A rider on its horse: the horse's `AnimationPlayer`, and the rider's rig
/// with the parent and transform it had standing, which it takes back on
/// getting down.
struct Seated {
    player: Entity,
    rider: Entity,
    parent: Entity,
    standing: Transform,
}

impl Mount {
    /// The `AnimationPlayer` the animator drives the actor's gaits on, the
    /// horse's once the rider is seated.
    pub fn driven(&self) -> Option<Entity> {
        self.seated.as_ref().map(|s| s.player)
    }
}

/// Asks the server to get the player on its horse or off it when / is
/// pressed, and to change its second mount when K is.
pub fn request(
    mut keys: crate::systems::help::Keys,
    player: Query<(Entity, Option<&Status>), (With<Actor>, With<PlayerControlled>)>,
    mut writer: MessageWriter<Try>,
) {
    // A view has no character, and no horse
    let Ok((ent, status)) = player.single() else { return };
    let mut keys = keys.world();
    if keys.pressed(KEYCODE_MOUNT, "Get on your horse, or off it") {
        let on = Some(Kind::Horse).filter(|&horse| status.and_then(|s| s.mounted) != Some(horse));
        info!("mount: asking to ride {on:?}");
        writer.write(Try { event: Event::Mount { ent, on } });
    }
    if keys.pressed(KEYCODE_SECOND, "Change your second mount, got on by a jump in the air: a glider or skis") {
        let kind = if status.is_some_and(|s| s.second == Kind::Skis) { Kind::Glider } else { Kind::Skis };
        info!("mount: asking for {kind:?}");
        writer.write(Try { event: Event::Second { ent, kind } });
    }
}

impl Mount {
    pub fn horse(&self) -> Entity {
        self.horse
    }

    /// Whether it is ridden, and draws no wagon.
    pub fn ridden(&self) -> bool {
        self.wagon.is_none()
    }
}

/// Brings a horse under each actor that rides, once its own scene is
/// animated, and takes it away from each that got down: the rider stands
/// back where it stood. An actor on the road with a wagon gets the horse
/// ahead of it and the wagon under it.
pub fn saddle(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    actors: Query<(Entity, Option<&Status>, Option<&Mount>, Option<&crate::systems::gathering::Gathering>), With<Animates>>,
    predicted: crate::systems::movement::Predicted,
) {
    let player = predicted.rider();
    for (actor, status, mount, doing) in &actors {
        let hauling = doing.is_some_and(|doing| doing.0 == common::gathering::Activity::Haul);
        let rides = match player {
            Some((player, rides)) if player == actor => rides,
            _ => status.and_then(|s| s.mounted),
        };
        let mounted = rides == Some(Kind::Horse) || hauling;
        match mount {
            None if mounted => {
                let horse = commands.spawn((
                    Name::new("mount:horse"),
                    WorldAssetRoot(asset_server.load(GltfAssetLabel::Scene(0).from_asset(horse()))),
                    Rig(asset_server.load(horse())),
                    if hauling { Transform::from_xyz(0.0, 0.0, -DRAWN_AHEAD) } else { Transform::IDENTITY },
                    ChildOf(actor),
                )).id();
                let wagon = hauling.then(|| {
                    commands
                        .spawn((Name::new("mount:wagon"), WorldAssetRoot(asset_server.load(GltfAssetLabel::Scene(0).from_asset(WAGON))), Transform::IDENTITY, ChildOf(actor)))
                        .id()
                });
                commands.entity(actor).insert(Mount { horse, seated: None, wagon });
                info!("mount: a horse {} {actor}", if hauling { "drawing the wagon of" } else { "under" });
            }
            Some(mount) if !mounted => {
                if let Some(seated) = &mount.seated {
                    commands.entity(seated.rider).insert((ChildOf(seated.parent), seated.standing));
                }
                commands.entity(mount.horse).despawn();
                if let Some(wagon) = mount.wagon {
                    commands.entity(wagon).despawn();
                }
                // The gait and the jump were the horse's
                commands.entity(actor).remove::<(Mount, Jumping)>();
                info!("mount: {actor} got down");
            }
            _ => {}
        }
    }
}

/// Seats each rider on its horse once both scenes are spawned: the horse's
/// player gets its clips, the rider's rig moves onto the saddle socket with
/// its seat on the socket's point at rest, and the rider sits its
/// `mounted` clip, or its idle where its asset has none.
#[allow(clippy::too_many_arguments)]
pub fn seat(
    mut commands: Commands,
    mut actors: Query<(Entity, &EntityType, &Animates, &Rig, &mut Mount)>,
    horses: Query<&Rig>,
    mut players: Query<&mut AnimationPlayer>,
    mut riders: Query<(&mut AnimationTransitions, &Clips)>,
    worn: Query<Entity, With<Worn>>,
    children: Query<&Children>,
    parents: Query<&ChildOf>,
    names: Query<&Name>,
    transforms: Query<&Transform>,
    gltfs: Res<Assets<Gltf>>,
    nodes: Res<Assets<GltfNode>>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
) {
    let pieces: HashSet<Entity> = worn.iter().collect();
    for (actor, &typ, animates, body_rig, mut mount) in actors.iter_mut().filter(|(.., m)| m.seated.is_none()) {
        let horse = mount.horse;
        let (Ok(horse_rig), Some(body_gltf)) = (horses.get(horse), gltfs.get(&body_rig.0)) else { continue };
        let Some(horse_gltf) = gltfs.get(&horse_rig.0) else { continue };
        let Some(player) = children.iter_descendants(horse).find(|&e| players.contains(e)) else { continue };
        let Some(socket) = children.iter_descendants(horse)
            .find(|&e| names.get(e).is_ok_and(|n| n.as_str() == "socket.saddle")) else { continue };
        let body = actor_name(typ);
        let Some(rider) = rig(actor, body, &children, &parents, &names, &pieces) else { continue };
        let (Some(saddle), Some(seat)) = (rest(horse_gltf, &nodes, "horse", "socket.saddle"), rest(body_gltf, &nodes, body, SEAT)) else {
            warn!("{body} has no {SEAT}, or the horse no saddle; it stays afoot");
            continue;
        };
        let (Ok(parent), Ok(&standing)) = (parents.get(rider), transforms.get(rider)) else { continue };

        let Ok(mut horse_player) = players.get_mut(player) else { continue };
        animate(player, &mut horse_player, horse_gltf, &nodes, &mut graphs, &mut commands);
        if let (Ok(mut rider_player), Ok((mut transitions, clips))) = (players.get_mut(animates.0), riders.get_mut(animates.0)) {
            if let Some(sitting) = clips.node(Clip::Mounted).or(clips.node(Clip::Idle)) {
                transitions.play(&mut rider_player, sitting, std::time::Duration::from_millis(300)).set_speed(1.).repeat();
            }
        }

        // The rig upright in the horse's frame, its seat on the saddle's
        // point, expressed under the socket
        if mount.wagon.is_some() {
            // On the wagon's bench, where the rig stood but for that
            let mut sat = standing;
            sat.translation += Vec3::new(0.0, BENCH.1, -BENCH.0);
            commands.entity(rider).insert(sat);
        } else {
            let upright = Mat4::from_translation(saddle.w_axis.truncate() - seat.w_axis.truncate()) * standing.to_matrix();
            commands.entity(rider).insert((ChildOf(socket), Transform::from_matrix(saddle.inverse() * upright)));
        }
        commands.entity(actor).remove::<Jumping>();
        mount.seated = Some(Seated { player, rider, parent: parent.parent(), standing });
        info!("mount: {actor} seated");
    }
}

/// The skis under an actor's feet, its children.
#[derive(Component)]
pub struct Skis([Entity; 2]);

/// Each ski: across, up and along, and how far to a side of the actor's
/// middle it lies, in world units.
const SKI: Vec3 = Vec3::new(0.1, 0.03, 1.7);
const APART: f32 = 0.14;

/// Lays a ski under each foot of an actor that has them on, along the ground
/// it stands on, and takes them away as they come off. Unbuilt: a model of
/// their own, poles, and a skier's stance.
pub fn ski(
    mut commands: Commands,
    actors: Query<(Entity, &Status, &Heading, &VisualPosition, &AirTime, Option<&Skis>), With<Animates>>,
    mut boards: Query<&mut Transform>,
    (map, origin): (Res<Map>, Res<RenderOrigin>),
    predicted: crate::systems::movement::Predicted,
    (mut meshes, mut materials): (ResMut<Assets<Mesh>>, ResMut<Assets<StandardMaterial>>),
) {
    let player = predicted.rider();
    for (actor, status, heading, visual, air, skis) in &actors {
        // The player's own go on by its replay, as its horse goes
        let skiing = match player {
            Some((player, rides)) if player == actor => rides,
            _ => status.mounted,
        } == Some(Kind::Skis);
        match skis {
            None if skiing => {
                let (mesh, material) = (meshes.add(Cuboid::from_size(SKI)), materials.add(Color::srgb(0.75, 0.16, 0.12)));
                let boards = [-APART, APART].map(|x| {
                    commands.spawn((Name::new("mount:ski"), Mesh3d(mesh.clone()), MeshMaterial3d(material.clone()), Transform::from_xyz(x, SKI.y / 2.0, 0.0), ChildOf(actor))).id()
                });
                commands.entity(actor).insert(Skis(boards));
            }
            Some(Skis(boards)) if !skiing => {
                boards.iter().for_each(|&board| commands.entity(board).despawn());
                commands.entity(actor).remove::<Skis>();
            }
            Some(Skis(laid)) => {
                let at = Position::new(origin.tile(), visual.current());
                let ahead = heading.to_world_dir();
                let over = |by: f32| {
                    let xz = at.offset.xz() + ahead * by;
                    let floor = map.stood(map.tile_at(at.tile, Vec3::new(xz.x, at.offset.y, xz.y)))?;
                    Some(surface_y_from(at.tile, xz, floor, &map))
                };
                let climbs = over(0.3).zip(over(-0.3)).filter(|_| !air.step.airborne()).map_or(0.0, |(fore, aft)| ((fore - aft) / 0.6).clamp(-1.0, 1.0));
                for &board in laid {
                    if let Ok(mut board) = boards.get_mut(board) {
                        board.rotation = Quat::from_rotation_x(climbs.atan());
                    }
                }
            }
            None => {}
        }
    }
}

/// The rest transform of the node named `target` in the frame of the scene
/// the node named `root` stands in, the root's own transform included.
fn rest(gltf: &Gltf, nodes: &Assets<GltfNode>, root: &str, target: &str) -> Option<Mat4> {
    fn find(handle: &Handle<GltfNode>, above: Mat4, target: &str, nodes: &Assets<GltfNode>) -> Option<Mat4> {
        let node = nodes.get(handle)?;
        let here = above * node.transform.to_matrix();
        if node.name == target {
            return Some(here);
        }
        node.children.iter().find_map(|child| find(child, here, target, nodes))
    }
    find(gltf.named_nodes.get(root)?, Mat4::IDENTITY, target, nodes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::{ecs::system::RunSystemOnce, world_serialization::WorldAsset};
    use common::grid::{HEX_RADIUS, RISE};
    use common_bevy::{
        components::{
            entity_type::decorator::Decorator,
            keybits::{KeyBits, KB_JUMP},
            position::Position,
            Air, AirTime, Turn,
        },
        resources::{map::Map, InputQueue, InputQueues, Queued},
        settings::Settings,
    };
    use qrz::Qrz;

    /// Skis are laid under an actor that has them on, and taken as they come off.
    #[test]
    fn skis_are_drawn_while_they_are_on() {
        let mut world = World::new();
        world.insert_resource(Map::new(qrz::Map::new(HEX_RADIUS, RISE)));
        world.init_resource::<RenderOrigin>();
        world.init_resource::<InputQueues>();
        world.init_resource::<Settings>();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<Assets<StandardMaterial>>();
        let rig = world.spawn_empty().id();
        let actor = world.spawn((Status { mounted: Some(Kind::Skis), ..default() }, Heading::default(), VisualPosition::default(), AirTime::default(), Animates(rig))).id();
        for _ in 0..2 {
            world.run_system_once(ski).unwrap();
        }
        assert_eq!(world.get::<Children>(actor).map_or(0, |children| children.len()), 2);
        world.get_mut::<Status>(actor).unwrap().mounted = None;
        world.run_system_once(ski).unwrap();
        assert_eq!(world.get::<Children>(actor).map_or(0, |children| children.len()), 0);
    }

    /// A rider is on no horse from the press that opens its glider, though
    /// it lets the glider go again before the server has said so.
    #[test]
    fn a_glide_over_before_the_server_hears_of_it_brings_no_horse_back() {
        let drawn = |presses: &[u16]| {
            let mut app = App::new();
            app.add_plugins((MinimalPlugins, AssetPlugin::default())).init_asset::<WorldAsset>().init_asset::<Gltf>();
            let map = Map::new(qrz::Map::new(HEX_RADIUS, RISE));
            for (q, r) in (-3..=3).flat_map(|q| (-3..=3).map(move |r| (q, r))) {
                map.insert(Qrz { q, r, z: 0 }, EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false }));
            }
            app.insert_resource(map).init_resource::<InputQueues>().init_resource::<Settings>();
            let world = app.world_mut();

            let riding = Status { mounted: Some(Kind::Horse), ..default() };
            let mut aloft = Position::at_tile(Qrz { q: 0, r: 0, z: 1 });
            aloft.offset.y = 40.0 * RISE;
            let falling = AirTime { state: Air::Falling(100), step: Air::Falling(100) };
            let rig = world.spawn_empty().id();
            let player = world.spawn((Actor, riding, aloft, Turn::default(), falling, Animates(rig))).id();
            let mut queue: std::collections::VecDeque<Queued> = presses.iter().enumerate().rev()
                .map(|(seq, &key_bits)| Queued::next(Event::Input { ent: player, key_bits: KeyBits::from(key_bits), dt: 30, seq: seq as u8 }))
                .collect();
            queue.back_mut().unwrap().under = Some(riding);
            world.resource_mut::<InputQueues>().extend_one((player, InputQueue { queue, ..default() }));

            world.run_system_once(saddle).unwrap();
            world.get::<Mount>(player).is_some()
        };
        assert!(drawn(&[0]), "it rides, falling or not");
        assert!(!drawn(&[0, KB_JUMP]), "under its glider");
        assert!(!drawn(&[0, KB_JUMP, 0, KB_JUMP, 0]), "its glider let go");
    }
}
