use std::time::Duration;

use bevy::{gltf::GltfNode, prelude::*, world_serialization::WorldInstanceReady};
use common::body::NOSE;

use crate::{components::*, systems::{following_turn, animator::{afoot, Clip, Clips, Rig}, mount::Mount}};
use common_bevy::{
    components::{
        behind::Behind,
        entity_type::{ actor::*, * },
        heading::*, keybits::*,
        look::People,
        position::{Position, VisualPosition},
        status::Status,
        *
    },
    message::{ Event, * },
    moment::Moment,
    plugins::nntree::NearestNeighbor,
    resources::map::Map,
    systems::movement::{room, support_y_from, swimming},
};

/// Plays an actor's scene once it is spawned: every clip its GLB holds, each
/// found by name (`animator::Clip`), the idle playing, which the animator
/// switches from.
pub(crate) fn ready(
    trigger: On<WorldInstanceReady>,
    mut commands: Commands,
    query: Query<(&EntityType, &Rig)>,
    mut q_player: Query<&mut AnimationPlayer>,
    q_child: Query<&Children>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    gltfs: Res<Assets<Gltf>>,
    nodes: Res<Assets<GltfNode>>,
) {
    let entity = trigger.entity;
    for child in q_child.iter_descendants(entity) {
        if let Ok(mut player) = q_player.get_mut(child) {
            // Another body's joints are others
            commands.entity(entity).insert(Animates(child)).remove::<crate::systems::waist::Waist>();

            let (&typ, rig) = query.get(entity).expect("couldn't get entity type");
            // The scene came from the file the rig holds, which names its
            // animations.
            let Some(gltf) = gltfs.get(&rig.0) else {
                warn!("{} has no Gltf asset loaded; its actor stays unanimated", get_asset(typ));
                continue;
            };
            animate(child, &mut player, gltf, &nodes, &mut graphs, &mut commands);
        }
    }
}

/// Gives the scene's `AnimationPlayer`, on `child`, a graph of every clip
/// `gltf` holds, the idle playing.
pub(crate) fn animate(
    child: Entity,
    player: &mut AnimationPlayer,
    gltf: &Gltf,
    nodes: &Assets<GltfNode>,
    graphs: &mut Assets<AnimationGraph>,
    commands: &mut Commands,
) {
    let (graph, clips, combos) = Clips::from_gltf(gltf, nodes);
    let handle = AnimationGraphHandle(graphs.add(graph));
    let mut transitions = AnimationTransitions::new();
    if let Some(idle) = clips.node(Clip::Idle) {
        transitions.play(player, idle, Duration::ZERO).set_speed(1.).repeat();
    }
    commands.entity(child)
        .insert(handle)
        .insert(transitions)
        .insert((clips, combos));
}

/// Exponential decay constant of the facing's easing between headings at
/// whole turn pace: a heading steps by a bearing at a time, and the body
/// turns through it ([`following_turn`]).
const FACING_EASE: f32 = 15.0;
/// Radians short of the heading at which the facing lands on it. Eased all
/// the way, the slerp never arrives: its last steps are a lerp and a
/// normalise that flip a component by an ulp indefinitely, and far from
/// the origin an ulp of rotation rounds a joint's world position across
/// a float step — the body shakes on screen.
const FACING_SNAP: f32 = 0.001;

/// The facing after `dt` seconds of turning from `current` toward
/// `heading` at `turn_pace`, the share of its turn the actor keeps
/// (`Status::turn_pace`): eased, and landed exactly once within the snap.
pub fn face(current: Quat, heading: Heading, turn_pace: f32, dt: f32) -> Quat {
    let facing: Quat = heading.into();
    if current.angle_between(facing) < FACING_SNAP {
        return facing;
    }
    current.slerp(facing, eased(turn_pace, dt))
}

/// How much of what is left of a turn the facing goes in `dt` seconds.
pub fn eased(turn_pace: f32, dt: f32) -> f32 {
    1.0 - (-following_turn(FACING_EASE, turn_pace) * dt).exp()
}

/// How an actor is drawn turned, each eased: the way it faces, and how far its
/// body is turned to its right under that for its gait to go the way it does
/// (`Clips::leans`), and its chest back on its own two feet
/// (`systems::waist`), in radians.
#[derive(Clone, Copy, Component, Default)]
pub struct Poise {
    facing: Quat,
    lean: f32,
    pub chest: f32,
}

impl Poise {
    /// Goes on for `dt` seconds toward facing `heading`, its body turned by
    /// `leans` bearings and, `afoot`, its chest back by as much, and says how it
    /// is then drawn.
    pub fn turned(&mut self, heading: Heading, leans: i32, afoot: bool, turn_pace: f32, dt: f32) -> Quat {
        self.facing = face(self.facing, heading, turn_pace, dt);
        let wanted = leans as f32 * std::f32::consts::TAU / HEADING_SLOTS as f32;
        for (turn, wanted) in [(&mut self.lean, wanted), (&mut self.chest, if afoot { wanted } else { 0.0 })] {
            let left = wanted - *turn;
            *turn = if left.abs() < FACING_SNAP { wanted } else { *turn + left * eased(turn_pace, dt) };
        }
        if self.lean == 0.0 { self.facing } else { self.facing * Quat::from_rotation_y(-self.lean) }
    }
}

/// Places each actor where it is drawn, turned toward its heading ([`Poise`]) —
/// or, sliding round a target, toward the way it goes, so it runs round rather
/// than sideways; the heading takes the turn back as the slide ends. It is
/// drawn off its place where that is nearer rock than it is wide
/// ([`Clear`]), its middle, its nose and its rear all clear of it; not at
/// work, whose tool meets what it works from its place, nor longer than a
/// tile, which lies where it has been (`systems::spine`). One that has fallen
/// sinks into the ground before it is gone (`systems::fallen`).
#[allow(clippy::type_complexity)]
pub fn update(
    mut query: Query<(
        &Heading, &mut Transform, &VisualPosition, Option<&Displacing>, Option<&Status>, Option<&EntityType>, Option<&KeyBits>, Option<&RemoteMotion>,
        (Option<&mut Clear>, Option<&Lies>, Option<&AirTime>, Has<crate::systems::gathering::Gathering>, Has<Behind>, Option<&DeathMarker>, Has<Viewed>),
        (&mut Poise, Option<&Animates>, Option<&Mount>),
    ), With<Loc>>,
    clips: Query<&Clips>,
    (map, origin): (Res<Map>, Res<crate::resources::RenderOrigin>),
    time: Res<Time>,
    sea: crate::plugins::water::Sea,
    settings: Res<common_bevy::settings::Settings>,
) {
    for (&heading, mut transform0, vis, displacing, status, typ, keys, motion, (clear, lies, air, works, long, fallen, viewed), (mut poise, animates, mount)) in &mut query {
        // The visual, not the position: the same value the camera reads,
        // whichever runs first. Afloat on the sea it rides the swell, as
        // the camera does.
        let place = vis.current();
        let sunk = fallen.map_or(0.0, |marker| crate::systems::fallen::depth(marker, viewed, Moment::ZERO + time.elapsed()));
        let final_pos = place + Vec3::Y * (sea.floats(place, typ, status) - sunk);
        let final_pos = final_pos + clear.map_or(Vec3::ZERO, |mut clear| {
            let mounted = status.and_then(|status| status.mounted);
            let identity = match typ {
                Some(EntityType::Actor(actor)) if !works && !long => Some(actor.identity),
                _ => None,
            };
            let draft = ActorIdentity::draft_of(typ, status);
            let wanted = identity.map_or(Vec2::ZERO, |identity| {
                let radius = identity.radius(mounted);
                let ends = identity.frame(mounted).map(|frame| {
                    let trunk = lies.and_then(|lies| lies.0).unwrap_or(heading.radians());
                    [Vec2::ZERO, heading.to_world_dir() * (NOSE - radius), -world_dir(trunk) * (frame.rear - radius).max(0.0)]
                });
                room(origin.tile(), place, ends.as_ref().map_or(&[Vec2::ZERO][..], |ends| &ends[..]), radius, draft, &map)
            });
            let out = clear.come(wanted, place, time.delta_secs());
            if out == Vec2::ZERO {
                return Vec3::ZERO;
            }
            // On the ground there as it is on the ground in its place
            let ground = |at: Vec2| map.stood(origin.tile_at(&map, Vec3::new(at.x, place.y, at.y))).map(|floor| support_y_from(origin.tile(), at, floor, draft, &map));
            let up = ground(place.xz()).zip(ground(place.xz() + out)).map_or(0.0, |(here, there)| there - here);
            let up = if air.is_none_or(|air| air.step.held_up()) && up.abs() < map.rise() { up } else { 0.0 };
            Vec3::new(out.x, up, out.y)
        });

        let circling = displacing.filter(|d| d.around.is_some())
            .and_then(|_| Heading::toward(vis.from, vis.to));
        // Its heading, which its targeting reads, is as it was, however its
        // body is turned to go.
        let course = keys.and_then(KeyBits::course).or(motion.and_then(|motion| motion.course)).filter(|_| circling.is_none());
        let afoot = afoot(status, air, swimming(Position::new(origin.tile(), place), ActorIdentity::draft_of(typ, status), &map));
        let gaits = mount.and_then(Mount::driven).or(animates.map(|animates| animates.0)).and_then(|body| clips.get(body).ok());
        let leans = gaits.zip(course).map_or(0, |(gaits, course)| gaits.leans(course, afoot));
        let turned = poise.turned(circling.unwrap_or(heading), leans, afoot, Status::turn_pace_of(status, &settings), time.delta_secs());
        // Written only when it moves: the same value written again marks
        // the whole rig changed and the skin is re-extracted for nothing.
        if transform0.translation != final_pos || transform0.rotation != turned {
            transform0.translation = final_pos;
            transform0.rotation = turned;
        }
    }
}

/// Takes what the server says of an actor: each component is set, or added
/// where it is the first said of it. A `Loc` is `movement::do_loc`'s, which
/// moves what is drawn with it.
pub fn do_incremental(mut commands: Commands, mut reader: MessageReader<Do>) {
    for message in reader.read() {
        let Do { event: Event::Incremental { ent, component } } = message else { continue };
        if let Ok(mut actor) = commands.get_entity(*ent) {
            component.clone().insert_into(&mut actor);
        }
    }
}

/// Dresses an actor the server has told the client of, with all that is
/// said of one: what is told of it next is laid over this.
pub fn do_spawn(
    mut commands: Commands,
    mut reader: MessageReader<Do>,
    asset_server: Res<AssetServer>,
    map: Res<Map>,
    origin: Res<crate::resources::RenderOrigin>,
) {
    for message in reader.read() {
        let Do { event: Event::Spawn { ent, typ, qrz, attrs } } = message else { continue };
        let ent = *ent;
        let typ = *typ;
        let qrz = *qrz;
        let attrs = *attrs;

        match typ {
            EntityType::Actor(desc) => {
                let loc = Loc::new(qrz);

                let attrs_val = attrs.unwrap_or_default();

                // One gone again in the same frame is met no more
                let Ok(mut entity_cmd) = commands.get_entity(ent) else { continue };

                // Where it is drawn, about the render origin.
                let spawn_world: Vec3 = origin.render_tile(&map, qrz);

                // A nest has no body: its den is drawn as the world's.
                if !matches!(desc.identity, ActorIdentity::Nest(_)) {
                    entity_cmd.insert((
                        WorldAssetRoot(asset_server.load(GltfAssetLabel::Scene(0).from_asset(get_asset(EntityType::Actor(desc))))),
                        Rig(asset_server.load(get_asset(EntityType::Actor(desc)))),
                    ));
                }
                entity_cmd
                    .insert((
                        loc,
                        typ,
                        Transform {
                            translation: spawn_world,
                            scale: Vec3::ONE * map.radius(),
                            ..default()},
                        GlobalTransform::default(),
                        AirTime { state: Air::Falling(0), step: Air::Grounded },
                        NearestNeighbor::new(ent, loc),
                        Heading::default(),
                        Turn::default(),
                        (crate::components::Lies::default(), crate::components::Clear::default(), Poise::default()),
                        KeyBits::default(),
                        Visibility::default(),
                        Position::at_tile(qrz),
                        VisualPosition::at(spawn_world),
                        // Simulated from the first frame, so one met
                        // standing falls onto the ground it is drawn on
                        RemoteMotion::default(),
                    ))
                    .insert((
                        attrs_val,
                        common_bevy::components::target::Target::default(), // For targeting system
                        common_bevy::components::AttackRange::default(),
                    ))
                    .observe(ready);
            }
            // A rune lies on the ground of its tile, the shared stone with
            // its glyph hung from the stone's face, and is targeted as
            // anyone on a side is
            EntityType::Rune(rune) => {
                let loc = Loc::new(qrz);
                let Some(floor) = map.stood(qrz) else { continue };
                let ground = common_bevy::systems::movement::surface_y_from(floor, Vec2::ZERO, floor, &map);
                let at = origin.render_tile(&map, floor) + Vec3::Y * ground;
                let Ok(mut entity_cmd) = commands.get_entity(ent) else { continue };
                entity_cmd.insert((
                    loc,
                    typ,
                    WorldAssetRoot(asset_server.load(GltfAssetLabel::Scene(0).from_asset(super::rune::STONE))),
                    Transform { translation: at, scale: Vec3::ONE * map.radius(), ..default() },
                    Visibility::default(),
                    NearestNeighbor::new(ent, loc),
                ));
                let stone = entity_cmd.id();
                commands.spawn((
                    super::rune::Glyph::default(),
                    WorldAssetRoot(asset_server.load(GltfAssetLabel::Scene(0).from_asset(super::rune::glyph_asset(rune)))),
                    Transform::default(),
                    Visibility::default(),
                    ChildOf(stone),
                ));
            }
            _ => continue,
        }
    }
}

/// The body an actor is drawn with, the stem of its rig under `actors/`
/// (`ActorIdentity::body`). A nest has none, and no name.
pub fn actor_name(typ: EntityType) -> &'static str {
    match typ {
        EntityType::Actor(desc) => desc.identity.body().unwrap_or(""),
        _ => panic!("couldn't find asset for entity type {:?}", typ)
    }
}

/// The body the garments and tools an actor wears are cut for, which names
/// each one's file under `models/`: its own, or for a kin's the one its people
/// is kin of.
pub fn cut_name(typ: EntityType) -> &'static str {
    let body = actor_name(typ);
    People::of_body(body).map_or(body, People::cut)
}

pub(crate) fn get_asset(typ: EntityType) -> String {
    format!("actors/{}-basic.glb", actor_name(typ))
}

#[cfg(test)]
mod facing_tests {
    use super::*;
    use common_bevy::systems::movement::turn_interval_ms;

    /// A turn eases in and then lands: the facing becomes the heading's
    /// rotation bit for bit and never moves again.
    #[test]
    fn the_facing_lands_on_the_heading_and_stays() {
        let heading = Heading::from_degrees(105.0);
        let target: Quat = heading.into();
        let mut facing = Quat::IDENTITY;
        for _ in 0..600 {
            facing = face(facing, heading, 1.0, 1.0 / 60.0);
        }
        assert_eq!(facing, target);
        for _ in 0..600 {
            let next = face(facing, heading, 1.0, 1.0 / 60.0);
            assert_eq!(next, facing);
            facing = next;
        }
    }

    /// A slower turn eases as much slower: when its next step is due, the
    /// body is as far through the last as it is at whole pace, so it never
    /// lands and rests between steps.
    #[test]
    fn the_facing_keeps_pace_with_the_turn() {
        let heading = Heading::from_degrees(15.0);
        let target: Quat = heading.into();
        let left = |pace: f32| {
            let interval = turn_interval_ms(pace).unwrap() as f32 / 1000.0;
            face(Quat::IDENTITY, heading, pace, interval).angle_between(target)
        };
        let whole = left(1.0);
        for pace in [0.6, 0.2, 2.0] {
            assert!((left(pace) - whole).abs() < 1e-3, "pace {pace}: {} left against {whole}", left(pace));
        }
    }
}
