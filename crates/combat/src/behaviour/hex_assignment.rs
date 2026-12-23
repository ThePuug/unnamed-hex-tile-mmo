//! Assigns each NPC in an engagement its own hex to stand on, round its own
//! target at its `AttackRange`, so each swings from its reach and never
//! closes past it. Those that chase one target spread round the ring, each
//! taking the free place furthest from those taken and, among places alike,
//! the one nearest it.

use bevy::prelude::*;
use bevy::platform::collections::HashMap;
use qrz::Qrz;

use common_bevy::{
    components::{
        Loc,
        behaviour::Side,
        resources::Health,
        target::Target,
        AttackRange,
    },
    plugins::nntree::NNTree,
    resources::map::Map,
};
use crate::behaviour::chase::{self, Chase};
use crate::engagement::{AssignedHex, EngagementMember, HexAssignment, Members, Ring};

/// Steps between two entries of a ring `slots` long, the shorter way
/// round: `min(|a - b|, slots - |a - b|)`.
pub fn angular_distance(a: usize, b: usize, slots: usize) -> usize {
    let diff = if a > b { a - b } else { b - a };
    diff.min(slots - diff)
}

/// Whether an NPC standing on `place` reaches a target on `target`, by the
/// measure its swing checks, `Loc::distance`: on a slope a hex at flat reach
/// may stand too far above or below to swing from.
fn swings_from(place: Qrz, target: Qrz, reach: u32) -> bool {
    Loc::new(place).distance(&Loc::new(target)) <= reach as i32
}

/// The hex each of `npcs` stands on, each given with the tile it is on
/// now. `available_reach` holds the free hexes of the ring at reach, each
/// with its index on that ring, `slots` long; `available_secondary` the
/// ring beyond, where an NPC with no place at reach waits.
///
/// Each takes the place at reach furthest round the ring from those taken
/// and, among places alike, the nearest to it, so it closes from the side
/// it approaches on. A fixed first pick sends a lone NPC round to one face
/// of its target, and two actors chasing each other leapfrog across the map.
pub fn calculate_assignments(
    npcs: &[(Entity, Qrz)],
    available_reach: &[(Qrz, usize)],
    slots: usize,
    available_secondary: &[Qrz],
) -> HashMap<Entity, Qrz> {
    let mut assignments = HashMap::default();
    let mut taken: Vec<usize> = Vec::new();
    for &(npc, from) in npcs {
        let at_reach = available_reach.iter()
            .filter(|(_, place)| !taken.contains(place))
            .min_by_key(|(hex, place)| {
                let spread = taken.iter().map(|t| angular_distance(*place, *t, slots)).min().unwrap_or(0);
                (std::cmp::Reverse(spread), hex.flat_distance(&from))
            });
        let hex = match at_reach {
            Some(&(hex, place)) => {
                taken.push(place);
                Some(hex)
            }
            None => available_secondary.iter().find(|hex| !assignments.values().any(|held| held == *hex)).copied(),
        };
        if let Some(hex) = hex {
            assignments.insert(npc, hex);
        }
    }
    assignments
}

/// Assigns the living NPCs of each engagement their hexes, those that chase
/// one target round it: as one takes a target or leaves it, falls, or its
/// target changes tile. One with no place left has none, and strikes from
/// wherever it is in reach.
pub fn assign_hexes(
    mut commands: Commands,
    mut engagements: Query<(&Members, &mut HexAssignment)>,
    npcs: Query<(&Loc, &Target, &AttackRange, &Health), (With<Chase>, With<EngagementMember>)>,
    sided: Query<&Loc, With<Side>>,
    map: Res<Map>,
    nntree: Res<NNTree>,
) {
    for (members, mut assigned) in &mut engagements {
        let mut rings: Vec<Ring> = Vec::new();
        for npc in members.iter() {
            let Ok((_, target, _, health)) = npcs.get(npc) else { continue };
            let Some(target) = target.entity.filter(|_| health.current() > 0.0) else { continue };
            let Ok(&at) = sided.get(target) else { continue };
            match rings.iter_mut().find(|ring| ring.target == target) {
                Some(ring) => ring.npcs.push(npc),
                None => rings.push(Ring { target, tile: *at, npcs: vec![npc] }),
            }
        }
        for ring in rings.iter().filter(|ring| !assigned.0.contains(ring)) {
            // Those round this target already choose first, so one that
            // joins them moves none that has come to its place, and of them
            // the nearest: with more than there are places, the furthest wait
            let held = assigned.0.iter().find(|held| held.target == ring.target);
            let mut pack: Vec<(Entity, Qrz)> = ring.npcs.iter().filter_map(|&npc| Some((npc, **npcs.get(npc).ok()?.0))).collect();
            pack.sort_by_key(|(npc, from)| (!held.is_some_and(|held| held.npcs.contains(npc)), from.flat_distance(&ring.tile)));
            // The reach every one of them swings from
            let reach = ring.npcs.iter().filter_map(|&npc| Some(npcs.get(npc).ok()?.2.0.max(1) as u32)).min().unwrap_or(1);

            // The standing tile over each floor of a ring round the target
            // that exists in terrain and is not crowded
            let standing = |round: Vec<Qrz>| -> Vec<(Qrz, usize)> {
                round.into_iter().enumerate()
                    .filter_map(|(i, hex)| {
                        let floor = map.stood(Qrz { z: ring.tile.z, ..hex })?;
                        chase::uncrowded(&nntree, floor).then_some((floor + Qrz::Z, i))
                    })
                    .collect()
            };
            let available_reach: Vec<(Qrz, usize)> = standing(ring.tile.ring(reach)).into_iter()
                .filter(|(hex, _)| swings_from(*hex, ring.tile, reach))
                .collect();
            let available_secondary: Vec<Qrz> = standing(ring.tile.ring(reach + 1)).into_iter().map(|(hex, _)| hex).collect();

            let places = calculate_assignments(&pack, &available_reach, 6 * reach as usize, &available_secondary);
            for &(npc, _) in &pack {
                match places.get(&npc) {
                    Some(&hex) => commands.entity(npc).insert(AssignedHex(hex)),
                    None => commands.entity(npc).remove::<AssignedHex>(),
                };
            }
        }
        if assigned.0 != rings {
            assigned.0 = rings;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TARGET: Qrz = Qrz { q: 0, r: 0, z: 0 };

    /// Every standing tile of the ring at `reach` round the target, each
    /// with its place on it
    fn ring(reach: u32) -> Vec<(Qrz, usize)> {
        TARGET.ring(reach).into_iter().map(|hex| hex + Qrz::Z).enumerate().map(|(i, hex)| (hex, i)).collect()
    }

    /// `count` NPCs, all standing on the target's tile
    fn pack(count: u32) -> Vec<(Entity, Qrz)> {
        (1..=count).map(|i| (Entity::from_raw_u32(i).unwrap(), TARGET + Qrz::Z)).collect()
    }

    fn place_of(hex: &Qrz, available: &[(Qrz, usize)]) -> usize {
        available.iter().find(|(h, _)| h == hex).unwrap().1
    }

    #[test]
    fn angular_distance_is_the_shorter_way_round() {
        assert_eq!(angular_distance(3, 3, 6), 0);
        assert_eq!(angular_distance(0, 1, 6), 1);
        assert_eq!(angular_distance(5, 0, 6), 1, "it wraps");
        assert_eq!(angular_distance(1, 4, 6), 3);
        for a in 0..6 {
            for b in 0..6 {
                assert_eq!(angular_distance(a, b, 6), angular_distance(b, a, 6));
            }
        }
    }

    #[test]
    fn a_place_too_far_up_or_down_the_slope_is_out_of_reach() {
        let level = Qrz { q: 2, r: 0, z: 0 };
        let one_step = Qrz { q: 2, r: 0, z: 1 };
        let above = Qrz { q: 1, r: 0, z: 3 };
        let below = Qrz { q: 1, r: 0, z: -3 };
        assert!(swings_from(level, TARGET, 2));
        assert!(swings_from(one_step, TARGET, 2));
        assert!(!swings_from(above, TARGET, 2));
        assert!(!swings_from(below, TARGET, 2));
    }

    #[test]
    fn first_pick_is_the_hex_nearest_the_npc() {
        let available = ring(1);
        let npc = Entity::from_raw_u32(1).unwrap();
        for (hex, place) in &available {
            let from = Qrz { q: hex.q * 4, r: hex.r * 4, z: 1 };
            let assignments = calculate_assignments(&[(npc, from)], &available, 6, &[]);
            assert_eq!(assignments[&npc], *hex, "from beyond place {place}");
        }
    }

    #[test]
    fn a_pair_stands_opposite_at_any_reach() {
        for reach in [1, 2] {
            let available = ring(reach);
            let slots = 6 * reach as usize;
            let assignments = calculate_assignments(&pack(2), &available, slots, &[]);
            let places: Vec<usize> = assignments.values().map(|hex| place_of(hex, &available)).collect();
            for hex in assignments.values() {
                assert_eq!(hex.flat_distance(&TARGET), reach as i32, "every place is at reach");
            }
            assert_eq!(angular_distance(places[0], places[1], slots), slots / 2, "reach {reach}");
        }
    }

    #[test]
    fn each_npc_takes_a_place_of_its_own() {
        let available = ring(1);
        let assignments = calculate_assignments(&pack(6), &available, 6, &[]);
        let mut places: Vec<usize> = assignments.values().map(|hex| place_of(hex, &available)).collect();
        places.sort();
        assert_eq!(places, vec![0, 1, 2, 3, 4, 5]);
    }

    #[test]
    fn with_no_place_at_reach_an_npc_waits_on_the_ring_beyond() {
        let available = vec![(Qrz { q: 1, r: 0, z: 1 }, 3), (Qrz { q: 0, r: 1, z: 1 }, 2)];
        let secondary = vec![Qrz { q: 2, r: 0, z: 1 }];
        let assignments = calculate_assignments(&pack(3), &available, 6, &secondary);
        assert_eq!(assignments.len(), 3);
        let at_reach = assignments.values().filter(|hex| available.iter().any(|(h, _)| h == *hex)).count();
        assert_eq!(at_reach, 2);
        assert!(assignments.values().any(|hex| *hex == secondary[0]));

        let alone = calculate_assignments(&pack(1), &[], 6, &secondary);
        assert_eq!(alone.values().next(), Some(&secondary[0]));
    }

    /// An engagement of two melee NPCs either side of a target at the
    /// origin, on flat ground: the world, the target and the two NPCs.
    fn engaged() -> (App, Entity, [Entity; 2]) {
        use common_bevy::components::entity_type::EntityType;

        let mut app = App::new();
        app.add_plugins(common_bevy::plugins::nntree::NNTreePlugin);
        let world = app.world_mut();
        let tiles = Map::new(qrz::Map::new(1.0, 0.8));
        for q in -8..=8 {
            for r in -8..=8 {
                tiles.insert(Qrz { q, r, z: 0 }, EntityType::Decorator(default()));
            }
        }
        world.insert_resource(tiles);

        let target = world.spawn((Loc::new(TARGET + Qrz::Z), Side::PLAYERS)).id();
        let engagement = world.spawn(HexAssignment::default()).id();
        let npcs = [5, -5].map(|q| {
            world.spawn((
                Loc::new(Qrz { q, r: 0, z: 1 }),
                Chase { acquisition_range: 20, leash_distance: 0, roams: false },
                AttackRange::default(),
                Target { entity: Some(target), last_target: None },
                EngagementMember(engagement),
                Health { state: 100.0, max: 100.0 },
            )).id()
        });
        (app, target, npcs)
    }

    fn assign(world: &mut World) {
        use bevy::ecs::system::RunSystemOnce;
        world.run_system_once(assign_hexes).unwrap();
    }

    fn place(world: &World, npc: Entity) -> Option<Qrz> {
        world.get::<AssignedHex>(npc).map(|assigned| assigned.0)
    }

    #[test]
    fn places_are_assigned_afresh_as_the_target_moves_or_an_npc_falls_and_not_otherwise() {
        let (mut app, target, [near, other]) = engaged();
        let world = app.world_mut();
        assign(world);
        let first = place(world, near).expect("the first assignment places every NPC");
        assert_ne!(Some(first), place(world, other));

        // A place on the ring the rule puts neither of them on
        let taken = Qrz { q: 0, r: 2, z: 1 };
        assert_ne!(taken, first);
        world.entity_mut(near).insert(AssignedHex(taken));
        assign(world);
        assert_eq!(place(world, near), Some(taken), "nothing changed, so nothing is assigned afresh");

        world.get_mut::<Health>(other).unwrap().state = 0.0;
        assign(world);
        assert_ne!(place(world, near), Some(taken), "an NPC fell: assigned afresh");

        world.entity_mut(near).insert(AssignedHex(taken));
        assign(world);
        assign(world);
        assert_eq!(place(world, near), Some(taken), "once for the fall, and not again while it lies dead");

        world.entity_mut(target).insert(Loc::new(Qrz { q: 1, r: 0, z: 1 }));
        assign(world);
        assert_ne!(place(world, near), Some(taken), "the target moved: assigned afresh");
    }

    #[test]
    fn the_nearest_of_those_waiting_takes_the_place_that_opens() {
        let (mut app, target, _) = engaged();
        let world = app.world_mut();
        let engagement = world.spawn(HexAssignment::default()).id();
        let mut melee = |tile: Qrz| world.spawn((
            Loc::new(tile + Qrz::Z),
            Chase { acquisition_range: 20, leash_distance: 0, roams: false },
            AttackRange(1),
            Target { entity: Some(target), last_target: None },
            EngagementMember(engagement),
            Health { state: 100.0, max: 100.0 },
        )).id();
        // The further of the two that wait is the first of the engagement
        let (far, near) = (melee(Qrz { q: 7, r: 0, z: 0 }), melee(Qrz { q: 3, r: 0, z: 0 }));
        let round: Vec<Entity> = TARGET.ring(1).into_iter().map(melee).collect();
        let at_reach = |world: &World, npc: Entity| place(world, npc).is_some_and(|hex| hex.flat_distance(&TARGET) == 1);
        assign(world);
        assert!(round.iter().all(|&npc| at_reach(world, npc)), "those at reach already hold every place");
        assert!(!at_reach(world, near) && !at_reach(world, far));

        world.get_mut::<Health>(round[2]).unwrap().state = 0.0;
        assign(world);
        assert!(at_reach(world, near), "the nearest takes the one that opens");
        assert!(!at_reach(world, far));
    }

    /// Two of a pack on two players each stand round their own, and one
    /// that turns to the other's target joins it there, the one before it
    /// staying where it stands.
    #[test]
    fn each_of_a_pack_stands_round_its_own_target() {
        let (mut app, target, [near, other]) = engaged();
        let world = app.world_mut();
        let second = world.spawn((Loc::new(Qrz { q: -4, r: 4, z: 1 }), Side::PLAYERS)).id();
        world.get_mut::<Target>(other).unwrap().entity = Some(second);
        assign(world);
        let from = |world: &World, npc: Entity, of: Entity| place(world, npc).unwrap().flat_distance(world.get::<Loc>(of).unwrap());
        let reach = AttackRange::default().0;
        assert_eq!((from(world, near, target), from(world, other, second)), (reach, reach));

        let stands = place(world, other);
        world.get_mut::<Target>(near).unwrap().entity = Some(second);
        assign(world);
        assert_eq!(place(world, other), stands, "the one there first keeps its place");
        assert_eq!(from(world, near, second), reach);
        assert_ne!(place(world, near), stands);
    }
}
