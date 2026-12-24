//! The lock: the one foe the player keeps facing. Tab locks the foe it has
//! targeted and Tab again lets it go; right Shift, under the hand that moves,
//! changes it to the next foe on the side Left or Right is held toward, or with
//! neither to the next round. While it holds, the player faces that foe
//! wherever it goes ([`Lock::faces`]), at once, and Left and Right step round
//! it: what a mouse does for the hand that aims. It is the client's alone: the
//! server is told the heading with the keys (`KeyBits::faces`), and a target
//! with each skill that names one.

use std::cmp::Ordering;

use bevy::{ecs::system::SystemParam, prelude::*};
use common_bevy::{
    components::{behaviour::Side, heading::{Heading, SLOT_DEGREES}, position::Position, resources::{CombatState, Health}, status::Status, target::Target, Actor, Air, AirTime, Loc},
    plugins::nntree::NNTree,
    resources::{map::Map, InputQueues},
    systems::{bodies::{Held, Lain}, targeting::{is_in_facing_cone, FACING_ARC, TARGET_RADIUS}},
};
use qrz::Convert;

use crate::systems::{help::Keys, input::{KEYCODE_LEFT, KEYCODE_RIGHT}};

pub const KEYCODE_LOCK: KeyCode = KeyCode::Tab;
/// Changes the foe locked, while a movement key is held.
pub const KEYCODE_CHANGE: KeyCode = KeyCode::ShiftRight;
/// The lock's keys.
pub const KEYS: [KeyCode; 2] = [KEYCODE_LOCK, KEYCODE_CHANGE];

/// How far off the heading the player has the locked foe stands before it
/// takes another, in degrees: past half a step, or it would go back and forth
/// between two bearings a foe stands midway of.
const TURNS_FROM: f32 = 0.65 * SLOT_DEGREES;

/// The foe locked, if any, and the heading that faces it.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct Lock {
    pub foe: Option<Entity>,
    pub faces: Option<Heading>,
}

type Player = (With<Actor>, Without<crate::components::Displacing>);

/// Where the player stands and faces against its foes.
#[derive(SystemParam)]
pub struct Facing<'w, 's> {
    player: Query<'w, 's, (Entity, &'static Position, &'static Heading), Player>,
    positions: Query<'w, 's, (&'static Position, Lain)>,
    buffers: Res<'w, InputQueues>,
    map: Res<'w, Map>,
}

impl Facing<'_, '_> {
    /// The degrees `foe` stands off the player's heading ([`off`]).
    fn off(&self, foe: Entity) -> Option<f32> {
        let (_, _, &heading) = self.player.single().ok()?;
        Some(off(heading, self.bearing(foe)?))
    }

    /// The bearing of `foe`, in degrees, from where the player sees itself to
    /// where it sees the foe, or the nearest part of it. None where it stands on it.
    fn bearing(&self, foe: Entity) -> Option<f32> {
        let (player, position, _) = self.player.single().ok()?;
        let position = self.buffers.get(&player).and_then(|buffer| buffer.at).unwrap_or(*position);
        let (foe, body) = self.positions.get(foe).ok()?;
        // Of one longer than a tile, the nearest part of it: its front where
        // that is seen to be, and any other in the middle of its tile
        let nearest = body.nearest(Loc::new(position.tile));
        let (tile, offset) = if nearest == body.front() { (foe.tile, foe.offset) } else { (*nearest, Vec3::ZERO) };
        let between: Vec3 = self.map.convert(tile - position.tile);
        let to = (between + offset - position.offset).xz();
        (to.length() > 0.1).then(|| to.x.atan2(-to.y).to_degrees())
    }
}

/// The degrees a `bearing` stands off `heading`, clockwise, -180 to 180.
fn off(heading: Heading, bearing: f32) -> f32 {
    (bearing - heading.degrees() + 180.0).rem_euclid(360.0) - 180.0
}

/// The heading that faces a foe at `bearing` from one that faced it before.
fn faces(before: Heading, bearing: f32) -> Heading {
    if off(before, bearing).abs() > TURNS_FROM { Heading::from_degrees(bearing) } else { before }
}

/// Which of `others`, each by the degrees it stands off the heading and how
/// far, the lock goes to from one that stands `from` degrees off, to the
/// `side`, -1 left or 1 right: the next that way round, and of those on one
/// bearing the nearest.
fn beside(others: impl Iterator<Item = (Entity, f32, i32)>, from: f32, side: f32) -> Option<Entity> {
    others
        .map(|(ent, off, far)| (ent, (off - from) * side, far))
        .filter(|&(_, round, _)| round > 0.5)
        .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(Ordering::Equal).then(a.2.cmp(&b.2)))
        .map(|(ent, ..)| ent)
}

/// Which of `others` the lock changes to from one `from` degrees off: the next
/// to `side`, none where there is no other that way; or with no side given
/// (0) the next to the right, round to the furthest left from the last, so
/// pressed again it comes to every one of them.
fn change(others: &[(Entity, f32, i32)], from: f32, side: i8) -> Option<Entity> {
    let goes = |from: f32, side: f32| beside(others.iter().copied(), from, side);
    if side != 0 { goes(from, side as f32) } else { goes(from, 1.0).or_else(|| goes(-360.0, 1.0)) }
}

/// Works the lock's keys, and lets the lock go where it no longer holds: a
/// foe out of range is lost; one that fell passes it to the nearest foe in the
/// fight, if one is in sight. A body that steps before the foe locked takes
/// nothing of it: the lock is the player's to change, though it goes to none
/// that a body hides.
/// It holds on foot alone: a horse and a glider go the way they face, and come
/// round to it as they can.
#[allow(clippy::too_many_arguments)]
pub fn update(
    mut keys: Keys,
    player: Query<(Entity, &Loc, &Heading, &Target, &Side, Option<&Status>, &AirTime), With<Actor>>,
    foes: Query<(Lain, &Side, &Health, Option<&CombatState>)>,
    held: Res<Held>,
    nntree: Res<NNTree>,
    facing: Facing,
    mut kept: ResMut<Lock>,
) {
    let Ok((me, &here, &heading, target, &side, status, air)) = player.single() else {
        kept.set_if_neq(Lock::default());
        return;
    };
    let afoot = !status.is_some_and(|status| status.mounted) && air.step != Air::Gliding;
    let mut lock = kept.foe.filter(|_| afoot);
    let stands = |foe: Entity| foes.get(foe).ok().filter(|(_, theirs, health, _)| side.is_hostile_to(**theirs) && health.state > 0.0).map(|(body, ..)| body.nearest(here));
    // Degrees off the heading, for one the player has in its sight
    let sighted = |foe: Entity, at: Loc| {
        let off = facing.off(foe).unwrap_or(0.0);
        (off.abs() <= FACING_ARC && here.flat_distance(&at) <= TARGET_RADIUS as i32).then_some(off)
    };
    if let Some(foe) = lock {
        lock = match stands(foe) {
            Some(at) => (here.flat_distance(&at) <= TARGET_RADIUS as i32).then_some(foe),
            None => target.entity.filter(|&next| next != foe && foes.get(next).is_ok_and(|(.., combat)| combat.is_some_and(|combat| combat.in_combat))),
        };
    }
    let does = if lock.is_some() { "Let go of the foe you are locked on" } else { "Lock on to your target: you turn to face it, and Left and Right step round it" };
    let mut keys = keys.world();
    if keys.pressed(KEYCODE_LOCK, does) {
        lock = match lock {
            Some(_) => None,
            None => target.entity.filter(|&foe| afoot && stands(foe).is_some()),
        };
    }
    if keys.pressed(KEYCODE_CHANGE, "Change the foe you are locked on: to the next on the side you hold Left or Right toward, or the next round") {
        if let Some(foe) = lock {
            let way = keys.is_down(KEYCODE_RIGHT) as i8 - keys.is_down(KEYCODE_LEFT) as i8;
            let others: Vec<(Entity, f32, i32)> = nntree.within_tiles(here, TARGET_RADIUS as i64)
                .filter(|nn| nn.ent != me && nn.ent != foe && is_in_facing_cone(heading, here, nn.loc))
                .filter_map(|nn| {
                    let at = stands(nn.ent)?;
                    let off = sighted(nn.ent, at).filter(|_| held.hider(here, at, side, nn.ent).is_none())?;
                    Some((nn.ent, off, here.flat_distance(&at)))
                })
                .collect();
            lock = change(&others, facing.off(foe).unwrap_or(0.0), way).or(lock);
        }
    }
    let before = kept.faces.unwrap_or(heading);
    let faces = lock.map(|foe| facing.bearing(foe).map_or(before, |bearing| faces(before, bearing)));
    kept.set_if_neq(Lock { foe: lock, faces });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lock_goes_to_the_next_foe_that_side_and_no_further() {
        let ent = |i: u32| Entity::from_raw_u32(i).unwrap();
        let foes = [(ent(1), -50.0, 3), (ent(2), -20.0, 5), (ent(3), 10.0, 2), (ent(4), 35.0, 9), (ent(5), 35.0, 4)];
        let goes = |from, side| beside(foes.into_iter(), from, side);
        assert_eq!(goes(10.0, -1.0), Some(ent(2)));
        assert_eq!(goes(-20.0, -1.0), Some(ent(1)));
        assert_eq!(goes(-50.0, -1.0), None);
        assert_eq!(goes(10.0, 1.0), Some(ent(5)), "of two on one bearing the nearest");
        assert_eq!(goes(35.0, 1.0), None);
    }

    /// The lock stays on the foe chosen while another stands before it, and the
    /// key changes it to the one in sight and never to the one behind that.
    #[test]
    fn a_body_that_steps_between_takes_no_lock() {
        use bevy::ecs::system::RunSystemOnce;
        use common_bevy::{components::entity_type::{decorator::Decorator, EntityType}, plugins::nntree::NearestNeighbor, systems::bodies::{hold, Shut}};
        let mut world = World::new();
        let map = Map::new(qrz::Map::new(1.0, 0.8));
        let at = |q: i32| Loc::new(qrz::Qrz { q, r: 0, z: 1 });
        for q in -6..=6 {
            map.insert(qrz::Qrz { q, r: 0, z: 0 }, EntityType::Decorator(Decorator::default()));
        }
        world.insert_resource(map);
        world.init_resource::<NNTree>();
        world.init_resource::<Held>();
        world.init_resource::<Lock>();
        world.init_resource::<InputQueues>();
        world.init_resource::<ButtonInput<KeyCode>>();
        world.init_resource::<crate::systems::help::Help>();
        world.init_resource::<bevy::diagnostic::FrameCount>();
        world.init_resource::<crate::systems::focus::Focus>();
        let mut stands = |q: i32, side: Side| {
            let ent = world.spawn((at(q), side, Position::at_tile(*at(q)), Health::full(100.0), CombatState { in_combat: true, ..default() }, Shut::default())).id();
            world.entity_mut(ent).insert(NearestNeighbor::new(ent, at(q)));
            ent
        };
        let (me, before, chosen) = (stands(0, Side::PLAYERS), stands(1, Side::WILD), stands(3, Side::WILD));
        world.entity_mut(me).insert((Actor, Heading::from_hex(qrz::Qrz { q: 1, r: 0, z: 0 }), Target::default(), AirTime::default()));
        world.insert_resource(Lock { foe: Some(chosen), faces: None });
        world.run_system_once(hold).unwrap();
        assert_eq!(world.resource::<Held>().hider(at(0), at(3), Side::PLAYERS, chosen), Some(before));
        world.run_system_once(update).unwrap();
        assert_eq!(world.resource::<Lock>().foe, Some(chosen));

        world.resource_mut::<ButtonInput<KeyCode>>().press(KEYCODE_CHANGE);
        world.run_system_once(update).unwrap();
        assert_eq!(world.resource::<Lock>().foe, Some(before));
        let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
        keys.release(KEYCODE_CHANGE);
        keys.clear();
        keys.press(KEYCODE_CHANGE);
        world.run_system_once(update).unwrap();
        assert_eq!(world.resource::<Lock>().foe, Some(before), "the one behind it is hidden");
    }

    /// Wherever its foe goes it faces it, to the nearest heading, and one
    /// midway of two has it hold to the one it had.
    #[test]
    fn it_faces_its_foe_and_does_not_waver_between_two_headings() {
        for bearing in [0.0, 44.0, 135.0, 181.0, 359.0] {
            let faced = faces(Heading::NORTH.turned(9), bearing);
            assert!(off(faced, bearing).abs() <= TURNS_FROM, "{bearing}: {faced:?}");
        }
        let midway = 0.5 * SLOT_DEGREES;
        for before in [Heading::NORTH, Heading::NORTH.turned(1)] {
            assert_eq!([midway - 1.0, midway + 1.0].map(|bearing| faces(before, bearing)), [before; 2]);
        }
    }

    /// Changed over and over with no side given it comes to every foe in
    /// sight, and to a side it stops at the last there.
    #[test]
    fn a_change_with_no_side_goes_round_them_all() {
        let ent = |i: u32| Entity::from_raw_u32(i).unwrap();
        let foes = [(ent(1), -50.0, 3), (ent(2), -20.0, 5), (ent(3), 10.0, 2), (ent(4), 35.0, 9)];
        let from = |at: Entity, side: i8| {
            let others: Vec<_> = foes.into_iter().filter(|&(foe, ..)| foe != at).collect();
            change(&others, foes.iter().find(|&&(foe, ..)| foe == at).unwrap().1, side)
        };
        let mut at = ent(2);
        let met: Vec<Entity> = (0..4).map(|_| { at = from(at, 0).unwrap(); at }).collect();
        assert_eq!(met, [ent(3), ent(4), ent(1), ent(2)]);
        assert_eq!((from(ent(1), -1), from(ent(4), 1), from(ent(3), -1)), (None, None, Some(ent(2))));
        assert_eq!(change(&[], 0.0, 0), None, "alone in sight, it stays");
    }
}
