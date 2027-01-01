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
    components::{behaviour::PlayerControlled, entity_type::EntityType, position::{Position, VisualPosition}, status::Status, Actor, AirTime},
    message::{Event, Try},
    resources::map::Map,
    systems::movement::{short_way, surface_y_from},
};

use crate::{
    components::Animates,
    resources::RenderOrigin,
    systems::{
        actor::{actor_name, animate},
        animator::{Clip, Clips, Jumping, Rig},
        closeup::CloseupCamera,
        equipment::{rig, Worn},
    },
};

/// The key that gets on the horse, or off it.
pub const KEYCODE_MOUNT: KeyCode = KeyCode::Slash;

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
/// pressed.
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

/// An actor on skis: one under each foot, its children, and how it leans.
#[derive(Component)]
pub struct Skis {
    pair: [Entity; 2],
    /// The joint of each foot, and that at rest in the actor's frame
    feet: Option<[(Entity, Quat, Vec3); 2]>,
    /// Its rig's root, and how that stands with no lean; none until its scene
    /// is there, and it is off its horse
    stands: Option<(Entity, Transform)>,
    /// The joint its chest goes by, and that as its clip had it, while bent
    chest: Option<Entity>,
    clip: Option<Quat>,
    /// The bearing it was last drawn at, and its lean, to its left, in radians
    facing: Option<f32>,
    lean: f32,
    /// How the ground is drawn to climb under it, ahead and to its right, and how
    /// far it stands over that, each come to as the ground changes and in the air
    ground: Vec3,
}

const SKI: &str = "models/ski.glb";
/// How thick a ski is under the boot, in world units.
const SOLE: f32 = 0.05;
/// What a skier leans against as it turns, in world units a second a second:
/// the turn that has it lean halfway over. The most it leans; how fast it
/// comes to; and how much of it the chest keeps out of.
const LEANS_BY: f32 = 32.0;
const MOST: f32 = 0.6;
const LEAN_EASE: f32 = 7.0;
/// How fast its skis come to lie as the ground under them does, which bends at
/// every tile and is gone at once in the air.
const LIES_EASE: f32 = 14.0;
const UPRIGHT: f32 = 0.5;
/// How far to a side a foot stands, and how far past its rider's lean a ski
/// rolls to lie on ground that slopes across it.
const APART: f32 = 0.11;
const ROLLS: f32 = 0.25;

/// How far over a skier leans to its left, at `speed` in world units a second
/// and turning to its left at `turns` radians a second.
fn leaning(speed: f32, turns: f32) -> f32 {
    (speed * turns / LEANS_BY).atan().clamp(-MOST, MOST)
}

/// Has a ski drawn before anyone wears one: a speck ahead of the camera, too
/// small to cover a pixel. A mesh on no skeleton has a pipeline of its own,
/// compiled as the first is drawn, and until it is the skis are not seen.
pub fn warm(mut commands: Commands, asset_server: Res<AssetServer>, camera: Single<Entity, (With<Camera3d>, Without<CloseupCamera>)>) {
    let speck = Transform::from_xyz(0.0, 0.0, -1.0).with_scale(Vec3::splat(1e-5));
    commands.spawn((Name::new("mount:warm"), WorldAssetRoot(asset_server.load(GltfAssetLabel::Scene(0).from_asset(SKI))), speck, ChildOf(*camera)));
}

/// Puts skis under an actor that has them on, and takes them away as they come
/// off, their rider upright again. Unbuilt: poles.
#[allow(clippy::type_complexity)]
pub fn ski(
    mut commands: Commands,
    mut actors: Query<(Entity, &EntityType, &Status, &Rig, Option<&mut Skis>, Has<Mount>), With<Animates>>,
    (gltfs, nodes): (Res<Assets<Gltf>>, Res<Assets<GltfNode>>),
    asset_server: Res<AssetServer>,
    transforms: Query<&Transform>,
    children: Query<&Children>,
    parents: Query<&ChildOf>,
    names: Query<&Name>,
    worn: Query<Entity, With<Worn>>,
    predicted: crate::systems::movement::Predicted,
) {
    let player = predicted.rider();
    for (actor, &typ, status, file, skis, rides) in &mut actors {
        // The player's own go on by its replay, as its horse goes
        let skiing = match player {
            Some((player, rides)) if player == actor => rides,
            _ => status.mounted,
        } == Some(Kind::Skis);
        match skis {
            None if skiing => {
                let pair = [(); 2].map(|_| commands.spawn((Name::new("mount:ski"), WorldAssetRoot(asset_server.load(GltfAssetLabel::Scene(0).from_asset(SKI))), Transform::IDENTITY, ChildOf(actor))).id());
                commands.entity(actor).insert(Skis { pair, feet: None, stands: None, chest: None, clip: None, facing: None, lean: 0.0, ground: Vec3::ZERO });
            }
            Some(skis) if !skiing => {
                skis.pair.iter().for_each(|&ski| commands.entity(ski).despawn());
                if let Some((root, standing)) = skis.stands {
                    commands.entity(root).try_insert(standing);
                }
                if let Some((chest, clip)) = skis.chest.zip(skis.clip) {
                    commands.entity(chest).entry::<Transform>().and_modify(move |mut joint| joint.rotation = clip);
                }
                commands.entity(actor).remove::<Skis>();
            }
            Some(mut skis) if skis.stands.is_none() && !rides => {
                let pieces: HashSet<Entity> = worn.iter().collect();
                let Some(root) = rig(actor, actor_name(typ), &children, &parents, &names, &pieces) else { continue };
                skis.stands = transforms.get(root).ok().map(|&standing| (root, standing));
                let joint = |of: &str| children.iter_descendants(root).find(|&joint| names.get(joint).is_ok_and(|name| name.as_str() == of));
                skis.chest = joint("spine1");
                let Some(gltf) = gltfs.get(&file.0) else { continue };
                let foot = |of: &str| {
                    let (_, turned, at) = rest(gltf, &nodes, actor_name(typ), of)?.to_scale_rotation_translation();
                    Some((joint(of)?, turned, at))
                };
                skis.feet = foot("foot.L").zip(foot("foot.R")).map(|(left, right)| [left, right]);
            }
            _ => {}
        }
    }
}

/// Puts each skier's chest back as its clip had it, before the clip goes on.
pub fn straighten(mut skiers: Query<&mut Skis>, mut transforms: Query<&mut Transform>) {
    for mut skis in &mut skiers {
        if let (Some(clip), Some(chest)) = (skis.clip.take(), skis.chest) {
            if let Ok(mut joint) = transforms.get_mut(chest) {
                joint.rotation = clip;
            }
        }
    }
}

/// Leans each skier into its turn, by how hard it turns as it is drawn, its
/// chest less than its legs, and has a ski follow each foot, laid along the
/// ground and across it.
pub fn lean(
    mut skiers: Query<(Entity, &mut Skis, &VisualPosition, &AirTime)>,
    mut transforms: Query<&mut Transform>,
    parents: Query<&ChildOf>,
    (map, origin): (Res<Map>, Res<RenderOrigin>),
    time: Res<Time>,
) {
    let dt = time.delta_secs();
    for (actor, mut skis, visual, air) in &mut skiers {
        let Ok(&placed) = transforms.get(actor) else { continue };
        let facing = placed.rotation.to_euler(EulerRot::YXZ).0;
        if dt > 0.0 {
            let turns = short_way(facing - skis.facing.unwrap_or(facing)) / dt;
            let speed = if visual.duration > 0.0 { (visual.to - visual.from).xz().length() / visual.duration } else { 0.0 };
            let wanted = if air.step.airborne() { 0.0 } else { leaning(speed, turns) };
            skis.lean += (wanted - skis.lean) * (1.0 - (-LEAN_EASE * dt).exp());
        }
        skis.facing = Some(facing);

        let at = Position::new(origin.tile(), visual.current());
        let height = |along: Vec3| {
            let xz = at.offset.xz() + (placed.rotation * along).xz();
            let floor = map.stood(map.tile_at(at.tile, Vec3::new(xz.x, at.offset.y, xz.y)))?;
            Some(surface_y_from(at.tile, xz, floor, &map))
        };
        // How the ground rises from one side of its feet to the other
        let rises = |along: Vec3| height(along).zip(height(-along)).filter(|_| !air.step.airborne()).map_or(0.0, |(far, near)| ((far - near) / (2.0 * along.length())).clamp(-1.0, 1.0));
        let (climbs, across) = (rises(Vec3::NEG_Z * 0.3).atan(), rises(Vec3::X * 0.3).atan());
        let over = (across.tan() - (skis.lean + (across - skis.lean).clamp(-ROLLS, ROLLS)).tan()).abs().min(0.6);
        skis.ground = skis.ground + (Vec3::new(climbs, across, over) - skis.ground) * (1.0 - (-LIES_EASE * dt).exp());
        let Vec3 { x: climbs, y: across, z: over } = skis.ground;
        let rolls = (across - skis.lean).clamp(-ROLLS, ROLLS);
        // Over the ground by a ski, and as much as its lower one would lie in it
        let up = Vec3::Y * (SOLE + APART * over);
        let Some((root, standing)) = skis.stands else { continue };
        let leans = Quat::from_rotation_z(skis.lean);
        if let Ok(mut root) = transforms.get_mut(root) {
            root.set_if_neq(Transform { translation: up + leans * standing.translation, rotation: leans * standing.rotation, ..standing });
        }
        // Of a joint, in the actor's frame
        let stands = |joint: Entity, transforms: &Query<&mut Transform>| {
            std::iter::once(joint).chain(parents.iter_ancestors(joint)).take_while(|&e| e != actor)
                .filter_map(|e| transforms.get(e).ok())
                .fold(Mat4::IDENTITY, |below, above| above.to_matrix() * below)
        };
        if let Some(chest) = skis.chest {
            let (_, whole, _) = stands(chest, &transforms).to_scale_rotation_translation();
            // About the way it goes, whatever way the joint lies
            let back = Quat::from_rotation_z(-skis.lean * UPRIGHT);
            if let Ok(mut joint) = transforms.get_mut(chest) {
                skis.clip = Some(joint.rotation);
                joint.rotation = (joint.rotation * whole.inverse() * back * whole).normalize();
            }
        }
        let laid = Quat::from_rotation_x(climbs) * Quat::from_rotation_z(rolls);
        for ((foot, turned, at), ski) in skis.feet.into_iter().flatten().zip(skis.pair) {
            let (_, now, ankle) = stands(foot, &transforms).to_scale_rotation_translation();
            let turns = now * turned.inverse();
            // Down from the ankle to under the sole, and up the slope as far
            // ahead as it is
            let under = ankle - turns * Vec3::Y * (at.y + SOLE);
            let place = Transform { translation: under - Vec3::Y * under.z * climbs.tan(), rotation: laid * turns, ..default() };
            if let Ok(mut ski) = transforms.get_mut(ski) {
                ski.set_if_neq(Transform { scale: ski.scale, ..place });
            }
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

    /// A ski is before the camera from the start, whoever has any on.
    #[test]
    fn a_ski_is_drawn_before_it_is_worn() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default())).init_asset::<WorldAsset>();
        let world = app.world_mut();
        let camera = world.spawn(Camera3d::default()).id();
        world.run_system_once(warm).unwrap();
        let &[speck] = &world.get::<Children>(camera).unwrap()[..] else { panic!("one speck") };
        assert!(world.get::<Transform>(speck).unwrap().translation.z < 0.0, "ahead of it");
        let file = world.get::<WorldAssetRoot>(speck).unwrap().0.path().unwrap().to_string();
        assert!(file.starts_with(SKI), "{file}");
    }

    /// Skis are laid under an actor that has them on, and taken as they come off.
    #[test]
    fn skis_are_drawn_while_they_are_on() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default())).init_asset::<WorldAsset>().init_asset::<Gltf>().init_asset::<GltfNode>();
        let world = app.world_mut();
        world.insert_resource(Map::new(qrz::Map::new(HEX_RADIUS, RISE)));
        world.init_resource::<RenderOrigin>();
        world.init_resource::<InputQueues>();
        world.init_resource::<Settings>();
        world.init_resource::<common_bevy::tuning::Tuning>();
        let rig = world.spawn_empty().id();
        let actor = world.spawn((Status { mounted: Some(Kind::Skis), ..default() }, player(), Animates(rig), Rig(Handle::default()))).id();
        for _ in 0..2 {
            world.run_system_once(ski).unwrap();
        }
        assert_eq!(world.get::<Children>(actor).map_or(0, |children| children.len()), 2);
        world.get_mut::<Status>(actor).unwrap().mounted = None;
        world.run_system_once(ski).unwrap();
        assert_eq!(world.get::<Children>(actor).map_or(0, |children| children.len()), 0);
    }

    fn player() -> EntityType {
        use common_bevy::components::entity_type::actor::{ActorIdentity, ActorImpl, Approach, Origin, Resilience};
        EntityType::Actor(ActorImpl::new(Origin::Evolved, Approach::Direct, Resilience::Vital, ActorIdentity::Player(default())))
    }

    /// A skier leans into its turn, further the harder it turns, never over,
    /// and is upright again when it comes off its skis.
    #[test]
    fn a_skier_leans_into_its_turn() {
        assert_eq!(leaning(15.0, 0.0), 0.0);
        assert!(leaning(15.0, 1.0) > leaning(8.0, 1.0) && leaning(8.0, 1.0) > 0.0);
        assert_eq!(leaning(15.0, -1.0), -leaning(15.0, 1.0));
        assert_eq!(leaning(1e4, 9.0), MOST);

        let mut app = App::new();
        app.add_plugins(MinimalPlugins).init_resource::<RenderOrigin>();
        let world = app.world_mut();
        world.insert_resource(Map::new(qrz::Map::new(HEX_RADIUS, RISE)));
        let mut goes = VisualPosition::default();
        (goes.to, goes.duration) = (Vec3::NEG_Z * 0.5, 1.0 / 32.0);
        let actor = world.spawn((Transform::IDENTITY, goes, AirTime::default())).id();
        let root = world.spawn((Transform::IDENTITY, ChildOf(actor))).id();
        let chest = world.spawn((Transform::from_xyz(0.0, 1.0, 0.0), ChildOf(root))).id();
        let foot = world.spawn((Transform::from_xyz(0.1, 0.1, 0.0), ChildOf(root))).id();
        let pair = [(); 2].map(|_| world.spawn((Transform::IDENTITY, ChildOf(actor))).id());
        let feet = Some([(foot, Quat::IDENTITY, Vec3::new(0.1, 0.1, 0.0)); 2]);
        world.entity_mut(actor).insert(Skis { pair, feet, stands: Some((root, Transform::IDENTITY)), chest: Some(chest), clip: None, facing: None, lean: 0.0, ground: Vec3::ZERO });
        for step in 0..40 {
            world.resource_mut::<Time>().advance_by(std::time::Duration::from_millis(16));
            // To its left, which is counter-clockwise from above
            world.get_mut::<Transform>(actor).unwrap().rotation = Quat::from_rotation_y(step as f32 * 0.025);
            world.run_system_once(straighten).unwrap();
            assert_eq!(world.get::<Transform>(chest).unwrap().rotation, Quat::IDENTITY);
            world.run_system_once(lean).unwrap();
        }
        let head = world.get::<Transform>(root).unwrap().rotation * Vec3::Y;
        assert!(head.x < -0.3 && head.y > 0.8, "its left is -x: {head}");
        let up = world.get::<Transform>(root).unwrap().rotation * world.get::<Transform>(chest).unwrap().rotation * Vec3::Y;
        assert!(up.x < -0.05 && up.x > head.x, "its chest is nearer upright: {up}");
        let ski = world.get::<Transform>(pair[0]).unwrap();
        assert!((ski.rotation * Vec3::Y).x < -0.1, "its ski goes with its foot");
        assert!((ski.translation.x - 0.1).abs() < 0.05 && ski.translation.y > 0.0, "and lies under it: {}", ski.translation);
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
            app.insert_resource(map).init_resource::<InputQueues>().init_resource::<Settings>().init_resource::<common_bevy::tuning::Tuning>();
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
