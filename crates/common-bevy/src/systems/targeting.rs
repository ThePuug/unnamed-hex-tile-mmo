//! Targeting by facing: whether a target lies within an arc of an actor's
//! heading, and which of the actors in reach it targets.
//!
//! A `Heading` is one of [`HEADING_SLOTS`] bearings clockwise from north;
//! the bearing to a target is measured the same way, and the two are
//! compared the short way round. Every actor strikes and targets within
//! [`FACING_ARC`] either side of its heading: the three forward hex faces,
//! whose tile-to-tile bearings lie 60° apart.

use bevy::prelude::*;

use crate::{
    components::{behaviour::Side, heading::*, *},
    plugins::nntree::*,
};

/// The half-angle either side of its heading every actor strikes and
/// targets within: the three forward hex faces.
pub const FACING_ARC: f32 = 60.0;

/// Whether `target_loc` lies within the forward faces of `caster_heading`
/// from `caster_loc`: [`FACING_ARC`] either side of it. A target on the
/// caster's own tile always does.
pub fn is_in_facing_cone(
    caster_heading: Heading,
    caster_loc: Loc,
    target_loc: Loc,
) -> bool {
    // Several may stand on one tile, each in the others' cone
    if *caster_loc == *target_loc {
        return true;
    }

    off_heading(caster_heading, caster_loc, target_loc) <= FACING_ARC
}

/// Degrees between `heading` and the bearing from `from` to `to`, the
/// shorter way round: 0 dead ahead to 180 dead behind.
pub fn off_heading(heading: Heading, from: Loc, to: Loc) -> f32 {
    let delta = (angle_between_locs(from, to) - heading.degrees()).abs();
    if delta > 180.0 { 360.0 - delta } else { delta }
}

/// Whether an attacker at `from` facing `heading` may strike `to`: every
/// attack, auto-attack or ability, lands only on a target in its arc,
/// [`FACING_ARC`] either side of its heading. An entity with no heading
/// faces every way.
pub fn faces(heading: Option<&Heading>, from: &Loc, to: &Loc) -> bool {
    faces_within(heading, from, to, FACING_ARC)
}

/// [`faces`] for an attacker that strikes within `arc` degrees either side
/// of its heading (`ActorAttributes::strike_arc`). A target in its own column,
/// on its tile or under it as it hangs there, is always in it.
pub fn faces_within(heading: Option<&Heading>, from: &Loc, to: &Loc, arc: f32) -> bool {
    heading.is_none_or(|heading| from.flat_distance(to) == 0 || off_heading(*heading, *from, *to) <= arc)
}

/// The ground a blow lands on, as its striker lies and faces: what the server
/// judges it by and the client marks.
#[derive(Clone, Copy, Debug)]
pub struct Ground {
    /// The tile it is struck from, and how far past its middle the way it goes,
    /// in tiles
    from: Loc,
    past: f32,
    /// Which way; every way, for one with no heading
    way: Option<Heading>,
    sweep: crate::message::Sweep,
    /// Whether its reach is a straight line's length and not a count of tiles
    straight: bool,
}

impl Ground {
    /// That of `ability`, None for what is no blow, by one that lies on `body`,
    /// its front first (`bodies::Lain::tiles`), facing `heading`. It is struck
    /// from its front the way it faces, but for a Swipe, which is its tail's:
    /// that swings from its hips, between the first two tiles behind it, the way
    /// what is behind them lies.
    pub fn of(ability: crate::message::AbilityType, mut body: impl Iterator<Item = Loc>, heading: Option<&Heading>, tuning: &crate::tuning::Tuning) -> Option<Self> {
        let sweep = ability.sweep(tuning)?;
        let front = body.next()?;
        if ability != crate::message::AbilityType::Swipe {
            return Some(Ground { from: front, past: 0.0, way: heading.copied(), sweep, straight: false });
        }
        let back = heading.map(|heading| heading.reversed());
        let (from, past, way) = match (body.next(), body.next()) {
            (Some(thigh), Some(tail)) => (thigh, 0.5, Heading::between(*thigh, *tail).or(back)),
            (Some(thigh), None) => (thigh, 0.5, Heading::between(*front, *thigh).or(back)),
            (None, _) => (front, 0.0, back),
        };
        Some(Ground { from, past, way, sweep, straight: true })
    }

    /// Where it is struck from
    pub fn from(&self) -> Loc {
        self.from
    }

    /// How many tiles about there it may lie on
    pub fn within(&self) -> u32 {
        (self.sweep.reach + self.past).max(0.0).ceil() as u32
    }

    /// Whether it lies on the tile of `at`: within its reach, height counted as
    /// every reach counts it, and its arc
    pub fn covers(&self, at: Loc) -> bool {
        let (from, sweep) = (self.from, self.sweep);
        if !self.straight {
            return from.distance(&at) as f32 <= sweep.reach && faces_within(self.way.as_ref(), &from, &at, sweep.half);
        }
        let way = self.way.map_or(Vec2::ZERO, Heading::to_world_dir);
        let (q, r) = ((at.q - from.q) as f32, (at.r - from.r) as f32);
        // In tiles, one to the next's middle, as headings lie: north is -y
        let to = Vec2::new(q * 3f32.sqrt() / 2.0, r + q / 2.0) - way * self.past;
        let climbs = (from.distance(&at) - from.flat_distance(&at)) as f32;
        to.length() + climbs <= sweep.reach && (way == Vec2::ZERO || to.length() < 1e-3 || way.angle_to(to).abs().to_degrees() <= sweep.half)
    }
}

/// Whether a strike from `from` lands on a target at `at` facing `heading`
/// from past its forward faces, a flank. A target with no heading is never
/// flanked.
pub fn flanked(heading: Option<&Heading>, at: &Loc, from: &Loc) -> bool {
    heading.is_some_and(|heading| !is_in_facing_cone(*heading, *at, *from))
}

/// Whether an actor with `status`, reaching `reach` tiles, goes unseen by a
/// foe `distance` tiles off: lurking beyond its own reach. No foe targets
/// it, acquires it or keeps it as a target then.
pub fn unseen(status: Option<&crate::components::status::Status>, reach: i32, distance: i32) -> bool {
    status.is_some_and(|status| status.is_lurking()) && distance > reach
}

/// The bearing from `from` to `to` in degrees clockwise from north, in
/// [0, 360): the six tile-to-tile bearings of the flat-top grid fall 60°
/// apart from north at 0.
fn angle_between_locs(from: Loc, to: Loc) -> f32 {
    // Calculate the difference vector in Qrz coordinates
    let dq = (to.q - from.q) as f32;
    let dr = (to.r - from.r) as f32;

    // Convert to Cartesian coordinates for flat-top hexes
    // Using standard flat-top hex conversion:
    // x = 3/2 * q
    // y = sqrt(3) * (r + q/2)
    let x = 1.5 * dq;
    let y = 1.732050808 * (dr + dq / 2.0); // sqrt(3) ≈ 1.732

    // Calculate angle using atan2 (returns radians, -π to π)
    // atan2(y, x) gives 0° for positive X axis
    let angle_rad = y.atan2(x);

    // Convert to degrees
    let mut angle_deg = angle_rad.to_degrees();

    // Flat-top hex: (q=1, r=0) = SE direction gives atan2 ≈ 30° in Cartesian.
    // We want SE to be 120° in our compass system, so add 90°.
    angle_deg += 90.0;

    // Normalize to [0, 360) range
    if angle_deg < 0.0 {
        angle_deg += 360.0;
    } else if angle_deg >= 360.0 {
        angle_deg -= 360.0;
    }

    angle_deg
}

/// How far a caster looks for a target, in tiles.
pub const TARGET_RADIUS: u32 = 30;

/// The entity a caster at `caster_loc` facing `caster_heading` targets: of
/// those `wanted` within [`TARGET_RADIUS`] and its facing cone, the
/// nearest, and among the equally near the one it `keep`s, its target now,
/// then the one nearest dead ahead: two on one tile never trade places by
/// the order they are found in. Never the caster itself.
///
/// One longer than a tile is looked for on each it lies on, and is as near as
/// the nearest the caster may strike. What is `hidden` there, behind a body of
/// its own side (`bodies::hider`), is passed over for the next.
///
/// The cone is the arc the caster strikes within, so whatever it may
/// strike it may target. `wanted` says who may be targeted at all: an
/// actor on a hostile side for an attack, one on the caster's own side for
/// an ally. Hostile and ally targets are picked by this one rule, so both
/// move with the heading alike.
pub fn select_target(
    caster_ent: Entity,
    caster_loc: Loc,
    caster_heading: Heading,
    nntree: &NNTree,
    wanted: impl Fn(Entity) -> bool,
    keep: Option<Entity>,
    hidden: impl Fn(Entity, Loc) -> bool,
) -> Option<Entity> {
    let mut seen: Vec<_> = nntree.tiles_within(caster_loc, TARGET_RADIUS as i64)
        // By entity, not location: several may stand on one tile
        .filter(|nn| nn.ent != caster_ent && wanted(nn.ent))
        .filter(|nn| is_in_facing_cone(caster_heading, caster_loc, nn.loc))
        .map(|nn| (
            nn.ent,
            nn.loc,
            caster_loc.flat_distance(&nn.loc) as u32,
            Some(nn.ent) != keep,
            off_heading(caster_heading, caster_loc, nn.loc),
        ))
        .collect();
    seen.sort_by(|a, b| a.2.cmp(&b.2).then(a.3.cmp(&b.3)).then(a.4.total_cmp(&b.4)));
    seen.into_iter().find(|&(ent, at, ..)| !hidden(ent, at)).map(|(ent, ..)| ent)
}

/// Points `target` at the actor `ent` faces from `loc` along `heading`
/// whose side it `wants` beside its own: a hostile side for a `Target`,
/// its own for an `AllyTarget`, and that is not `hidden` where it stands. With none in its arc the current target
/// clears and the last one stays, for a frame that keeps showing it. An
/// entity with no side targets nothing.
pub fn update_targets_impl(
    ent: Entity,
    loc: Loc,
    heading: Heading,
    target: &mut impl crate::components::target::Selection,
    nntree: &NNTree,
    side_of: impl Fn(Entity) -> Option<Side>,
    wants: impl Fn(Side, Side) -> bool,
    hidden: impl Fn(Entity, Loc) -> bool,
) {
    let keep = target.current();
    let picked = side_of(ent).and_then(|own| {
        select_target(ent, loc, heading, nntree, |other| {
            side_of(other).is_some_and(|side| wants(own, side))
        }, keep, hidden)
    });
    target.select(picked);
}

#[cfg(test)]
mod tests {
    use super::*;
    use qrz::Qrz;
    use crate::components::behaviour::PlayerControlled;
    use crate::components::entity_type::*;

    // ===== FACING CONE TESTS =====

    #[test]
    fn test_facing_cone_target_outside_cone() {
        // Heading SE (120°), target to the NW should be outside
        let heading = Heading::from_hex(Qrz { q: 1, r: 0, z: 0 }); // SE
        let caster = Loc::new(Qrz { q: 0, r: 0, z: 0 });
        let target = Loc::new(Qrz { q: -1, r: 0, z: 0 }); // North-west

        assert!(
            !is_in_facing_cone(heading, caster, target),
            "Target behind should not be in facing cone"
        );
    }

    #[test]
    fn test_facing_cone_target_at_same_tile() {
        // Target at same location as caster should return true
        // This handles cases where multiple entities occupy the same hex
        let heading = Heading::from_hex(Qrz { q: 1, r: 0, z: 0 });
        let caster = Loc::new(Qrz { q: 0, r: 0, z: 0 });
        let target = Loc::new(Qrz { q: 0, r: 0, z: 0 });

        assert!(
            is_in_facing_cone(heading, caster, target),
            "Should include targets on same tile (multiple entities on same hex)"
        );
    }

    #[test]
    fn test_facing_cone_all_six_headings() {
        // Test that each heading correctly identifies targets in front
        let test_cases = vec![
            (Qrz { q: 1, r: -1, z: 0 }, Qrz { q: 1, r: -1, z: 0 }, "North-east"),
            (Qrz { q: 1, r: 0, z: 0 }, Qrz { q: 1, r: 0, z: 0 }, "South-east"),
            (Qrz { q: 0, r: 1, z: 0 }, Qrz { q: 0, r: 1, z: 0 }, "South"),
            (Qrz { q: -1, r: 1, z: 0 }, Qrz { q: -1, r: 1, z: 0 }, "South-west"),
            (Qrz { q: -1, r: 0, z: 0 }, Qrz { q: -1, r: 0, z: 0 }, "North-west"),
            (Qrz { q: 0, r: -1, z: 0 }, Qrz { q: 0, r: -1, z: 0 }, "North"),
        ];

        let caster = Loc::new(Qrz { q: 0, r: 0, z: 0 });

        for (heading_qrz, target_offset, direction_name) in test_cases {
            let heading = Heading::from_hex(heading_qrz);
            let target = Loc::new(*caster + target_offset);

            assert!(
                is_in_facing_cone(heading, caster, target),
                "{}: Target directly ahead should be in cone",
                direction_name
            );
        }
    }

    #[test]
    fn test_facing_cone_boundary_precision() {
        // Test the 120° cone (±60° from heading)
        let heading = Heading::from_hex(Qrz { q: 1, r: 0, z: 0 }); // SE = 120°
        let caster = Loc::new(Qrz { q: 0, r: 0, z: 0 });

        // NE at 60° is 60° from SE heading (120°) - at edge of cone
        let target_ne = Loc::new(Qrz { q: 1, r: -1, z: 0 }); // Northeast at 60°
        assert!(
            is_in_facing_cone(heading, caster, target_ne),
            "Northeast (60° delta) should be at edge of 120° cone"
        );

        // Target (1,1) at ~150° is ~30° from SE (120°) - well within cone
        let target_150 = Loc::new(Qrz { q: 1, r: 1, z: 0 });
        assert!(
            is_in_facing_cone(heading, caster, target_150),
            "Target at ~30° delta should be well within 120° cone"
        );

        // SW at 240° is 120° from SE (120°) - outside cone
        let target_sw = Loc::new(Qrz { q: -1, r: 1, z: 0 }); // Southwest at 240°
        assert!(
            !is_in_facing_cone(heading, caster, target_sw),
            "Southwest (120° delta) should be outside 120° cone"
        );
    }

    // ===== ANGLE CALCULATION TESTS =====

    #[test]
    fn test_angle_between_locs_cardinal_directions() {
        let origin = Loc::new(Qrz { q: 0, r: 0, z: 0 });

        // Flat-top hex compass bearings
        let test_cases = vec![
            (Qrz { q: 0, r: -1, z: 0 }, 0.0, "North"),
            (Qrz { q: 1, r: -1, z: 0 }, 60.0, "Northeast"),
            (Qrz { q: 1, r: 0, z: 0 }, 120.0, "Southeast"),
            (Qrz { q: 0, r: 1, z: 0 }, 180.0, "South"),
            (Qrz { q: -1, r: 1, z: 0 }, 240.0, "Southwest"),
            (Qrz { q: -1, r: 0, z: 0 }, 300.0, "Northwest"),
        ];

        for (target_qrz, expected_angle, direction_name) in test_cases {
            let target = Loc::new(target_qrz);
            let angle = angle_between_locs(origin, target);

            // Allow small floating point error
            let diff = (angle - expected_angle).abs();
            assert!(
                diff < 5.0,
                "{}: Expected angle ~{}, got {} (diff: {})",
                direction_name, expected_angle, angle, diff
            );
        }
    }

    // ===== TARGET SELECTION TESTS =====

    // Helper function to create a test world with entities
    fn setup_test_world() -> (World, NNTree) {
        let world = World::new();
        let nntree = NNTree::new_for_test();
        (world, nntree)
    }

    /// An actor's side: players on their own, every other actor wild
    fn side_of(world: &World, ent: Entity) -> Option<Side> {
        matches!(world.get::<EntityType>(ent), Some(EntityType::Actor(_)))
            .then(|| if world.get::<PlayerControlled>(ent).is_some() { Side::PLAYERS } else { Side::WILD })
    }

    /// The actors hostile to `caster`: players against everyone else
    fn hostile(world: &World, caster: Entity) -> impl Fn(Entity) -> bool + '_ {
        move |ent| side_of(world, ent).zip(side_of(world, caster)).is_some_and(|(side, own)| side.is_hostile_to(own))
    }

    /// The actors on `caster`'s side
    fn ally(world: &World, caster: Entity) -> impl Fn(Entity) -> bool + '_ {
        move |ent| side_of(world, ent).zip(side_of(world, caster)).is_some_and(|(side, own)| side == own)
    }

    // Helper to spawn an actor at a location
    fn spawn_actor(world: &mut World, nntree: &mut NNTree, loc: Loc) -> Entity {
        use crate::components::entity_type::actor::*;

        let entity = world.spawn((
            EntityType::Actor(ActorImpl {
                origin: Origin::Evolved,
                approach: Approach::Direct,
                resilience: Resilience::Vital,
                identity: ActorIdentity::Npc(crate::archetype::EnemyArchetype::Berserker), // Test helper - generic NPC
            }),
            loc,
        )).id();

        nntree.insert(NearestNeighbor::new(entity, loc));
        entity
    }

    #[test]
    fn of_two_on_one_tile_the_one_kept_holds() {
        let (mut world, mut nntree) = setup_test_world();
        let caster_loc = Loc::new(Qrz { q: 0, r: 0, z: 0 });
        let heading = Heading::from_hex(Qrz { q: 1, r: 0, z: 0 });
        let caster = spawn_actor(&mut world, &mut nntree, caster_loc);
        world.entity_mut(caster).insert(PlayerControlled);
        let shared = Loc::new(Qrz { q: 2, r: 0, z: 0 });
        let first = spawn_actor(&mut world, &mut nntree, shared);
        let second = spawn_actor(&mut world, &mut nntree, shared);
        for kept in [first, second] {
            let picked = select_target(caster, caster_loc, heading, &nntree, hostile(&world, caster), Some(kept), |_, _| false);
            assert_eq!(picked, Some(kept), "its target now holds against an equal");
        }
        let nearer = spawn_actor(&mut world, &mut nntree, Loc::new(Qrz { q: 1, r: 0, z: 0 }));
        let picked = select_target(caster, caster_loc, heading, &nntree, hostile(&world, caster), Some(first), |_, _| false);
        assert_eq!(picked, Some(nearer), "but not against one nearer");
    }

    #[test]
    fn test_select_target_single_target_ahead() {
        let (mut world, mut nntree) = setup_test_world();

        let caster_loc = Loc::new(Qrz { q: 0, r: 0, z: 0 });
        let heading = Heading::from_hex(Qrz { q: 1, r: 0, z: 0 }); // South-east

        // Spawn caster (player)
        let caster = spawn_actor(&mut world, &mut nntree, caster_loc);
        world.entity_mut(caster).insert(PlayerControlled);

        // Spawn target directly ahead (east) - NPC
        let target = spawn_actor(&mut world, &mut nntree, Loc::new(Qrz { q: 1, r: 0, z: 0 }));

        let result = select_target(caster, caster_loc, heading, &nntree, hostile(&world, caster), None, |_, _| false);

        assert_eq!(result, Some(target), "Should select the target directly ahead");
    }

    #[test]
    fn test_select_target_no_targets() {
        let (mut world, mut nntree) = setup_test_world();

        let caster_loc = Loc::new(Qrz { q: 0, r: 0, z: 0 });
        let heading = Heading::from_hex(Qrz { q: 1, r: 0, z: 0 }); // South-east

        let caster = spawn_actor(&mut world, &mut nntree, caster_loc);
        world.entity_mut(caster).insert(PlayerControlled);

        let result = select_target(caster, caster_loc, heading, &nntree, hostile(&world, caster), None, |_, _| false);

        assert_eq!(result, None, "Should return None when no targets exist");
    }

    #[test]
    fn test_select_target_behind_caster() {
        let (mut world, mut nntree) = setup_test_world();

        let caster_loc = Loc::new(Qrz { q: 0, r: 0, z: 0 });
        let heading = Heading::from_hex(Qrz { q: 1, r: 0, z: 0 }); // South-east

        // Spawn target behind (west) - NPC
        spawn_actor(&mut world, &mut nntree, Loc::new(Qrz { q: -1, r: 0, z: 0 }));

        let caster = spawn_actor(&mut world, &mut nntree, caster_loc);
        world.entity_mut(caster).insert(PlayerControlled);

        let result = select_target(caster, caster_loc, heading, &nntree, hostile(&world, caster), None, |_, _| false);

        assert_eq!(result, None, "Should not select target behind caster");
    }

    #[test]
    fn test_select_target_nearest_wins() {
        let (mut world, mut nntree) = setup_test_world();

        let caster_loc = Loc::new(Qrz { q: 0, r: 0, z: 0 });
        let heading = Heading::from_hex(Qrz { q: 1, r: 0, z: 0 }); // South-east

        // Spawn targets at different distances, all in front - NPCs
        spawn_actor(&mut world, &mut nntree, Loc::new(Qrz { q: 3, r: 0, z: 0 })); // Far
        let nearest = spawn_actor(&mut world, &mut nntree, Loc::new(Qrz { q: 1, r: 0, z: 0 })); // Near
        spawn_actor(&mut world, &mut nntree, Loc::new(Qrz { q: 2, r: 0, z: 0 })); // Mid

        let caster = spawn_actor(&mut world, &mut nntree, caster_loc);
        world.entity_mut(caster).insert(PlayerControlled);

        let result = select_target(caster, caster_loc, heading, &nntree, hostile(&world, caster), None, |_, _| false);

        assert_eq!(result, Some(nearest), "Should select the nearest target");
    }

    #[test]
    fn test_select_target_geometric_tiebreaker() {
        let (mut world, mut nntree) = setup_test_world();

        let caster_loc = Loc::new(Qrz { q: 0, r: 0, z: 0 });
        let heading = Heading::from_hex(Qrz { q: 1, r: 0, z: 0 }); // South-east, 120°

        // Spawn two targets at same distance (1 hex away) - NPCs
        // One directly ahead (east), one at an angle (northeast)
        let directly_ahead = spawn_actor(&mut world, &mut nntree, Loc::new(Qrz { q: 1, r: 0, z: 0 })); // South-east
        spawn_actor(&mut world, &mut nntree, Loc::new(Qrz { q: 1, r: -1, z: 0 })); // Northeast

        let caster = spawn_actor(&mut world, &mut nntree, caster_loc);
        world.entity_mut(caster).insert(PlayerControlled);

        let result = select_target(caster, caster_loc, heading, &nntree, hostile(&world, caster), None, |_, _| false);

        assert_eq!(
            result, Some(directly_ahead),
            "Should select target closest to exact heading angle"
        );
    }

    #[test]
    fn test_select_ally_target_automatic_selects_nearest() {
        let (mut world, mut nntree) = setup_test_world();

        let caster_loc = Loc::new(Qrz { q: 0, r: 0, z: 0 });
        let heading = Heading::from_hex(Qrz { q: 1, r: 0, z: 0 }); // South-east

        // Spawn caster (player)
        let caster = spawn_actor(&mut world, &mut nntree, caster_loc);
        world.entity_mut(caster).insert(PlayerControlled);

        // Spawn allies at different distances
        let close_ally = spawn_actor(&mut world, &mut nntree, Loc::new(Qrz { q: 1, r: 0, z: 0 })); // Distance 1 (Close)
        world.entity_mut(close_ally).insert(PlayerControlled);

        let mid_ally = spawn_actor(&mut world, &mut nntree, Loc::new(Qrz { q: 5, r: 0, z: 0 })); // Distance 5 (Mid)
        world.entity_mut(mid_ally).insert(PlayerControlled);

        let far_ally = spawn_actor(&mut world, &mut nntree, Loc::new(Qrz { q: 11, r: 0, z: 0 }));
        world.entity_mut(far_ally).insert(PlayerControlled);

        let result = select_target(
            caster,
            caster_loc,
            heading,
            &nntree,
            ally(&world, caster),
            None,
            |_, _| false,
        );

        assert_eq!(
            result, Some(close_ally),
            "the nearest ally"
        );
    }
}
