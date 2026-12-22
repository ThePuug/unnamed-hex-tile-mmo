//! The movement an ability makes. Every such move is a walk over the ground
//! to a standing tile ([`away`], [`toward`]) and one [`slide`] there: the
//! actor stands on the tile at once on the server and is drawn sliding to
//! it on every client. A Leap's is made with the cast.
//!
//! A move goes where a walk would: a tile what stands on it fills stops it
//! as a cliff does ([`open`]).
//!
//! No such move carries an NPC past its [`Leash`]: the walk stops at the
//! last tile inside it, so a skill never sends its user home to heal. A
//! player has no leash.

use bevy::prelude::*;
use common_bevy::{
    components::{position::Position, Loc},
    message::{Component as MessageComponent, Do, Event as GameEvent},
    resources::map::Map,
    systems::movement::is_full,
};
use qrz::Qrz;

/// How long a leap's slide takes on screen.
pub const LEAP_MS: u16 = 250;

/// The leash an NPC's moves keep inside: within `reach` tiles of its `den`,
/// as its chase measures it (`behaviour::chase`).
#[derive(Clone, Copy, Debug)]
pub struct Leash {
    pub den: Qrz,
    pub reach: i32,
}

impl Leash {
    /// `ent`'s leash: its den's, at its chase's leash distance. None for an
    /// actor in no engagement, a player's.
    pub fn of(
        ent: Entity,
        leashed: &Query<(&crate::behaviour::chase::Chase, &crate::engagement::EngagementMember)>,
        dens: &Query<&Loc, With<crate::engagement::Engagement>>,
    ) -> Option<Leash> {
        let (chase, member) = leashed.get(ent).ok()?;
        let den = dens.get(member.0).ok()?;
        Some(Leash { den: **den, reach: chase.leash_distance })
    }

    /// Whether an actor on `leash`, or on none, may stand on `tile`
    fn holds(leash: Option<Leash>, tile: Qrz) -> bool {
        leash.is_none_or(|leash| tile.flat_distance(&leash.den) <= leash.reach)
    }
}

/// The floors a walker on `ground` may step to: those a step reaches,
/// but for one what stands on it fills
fn open(map: &Map, ground: Qrz) -> impl Iterator<Item = Qrz> + '_ {
    map.neighbors(ground).into_iter().map(|(floor, _)| floor).filter(|&floor| !is_full(map, floor))
}

/// The standing tile up to `tiles` steps away from `from`, walking the
/// ground from `at` along the line from `from` through it (`Qrz::beyond`),
/// and stopping where the ground or its `leash` does; `None` when not even
/// the first step can be taken. From `from`'s own tile, which no line
/// leads on from, the first step is any the ground allows and the line
/// runs on from it.
pub fn away(map: &Map, at: Qrz, from: Qrz, tiles: usize, leash: Option<Leash>) -> Option<Qrz> {
    let mut ground = map.stood(at)?;
    let line = match at.flat_distance(&from) {
        0 => open(map, ground).next().map_or(Vec::new(), |off| {
            std::iter::once(off).chain(off.beyond(at, tiles.saturating_sub(1))).collect()
        }),
        _ => at.beyond(from, tiles),
    };
    for next in line {
        let Some(floor) = open(map, ground)
            .find(|floor| (floor.q, floor.r) == (next.q, next.r))
            .filter(|&floor| Leash::holds(leash, floor))
        else {
            break;
        };
        ground = floor;
    }
    let landing = ground + Qrz::Z;
    (landing != at).then_some(landing)
}

/// The standing tile up to `tiles` steps toward `to`, walking the ground
/// from `at`, each step the neighbour nearest `to`, stopping beside it;
/// `None` when not even the first step closes on it.
pub fn toward(map: &Map, at: Qrz, to: Qrz, tiles: usize, leash: Option<Leash>) -> Option<Qrz> {
    let mut ground = map.stood(at)?;
    for _ in 0..tiles {
        let Some(next) = open(map, ground)
            .filter(|floor| floor.flat_distance(&to) >= 1)
            .min_by_key(|floor| floor.flat_distance(&to))
            .filter(|floor| floor.flat_distance(&to) < ground.flat_distance(&to))
            .filter(|&floor| Leash::holds(leash, floor))
        else {
            break;
        };
        ground = next;
    }
    let landing = ground + Qrz::Z;
    (landing != at).then_some(landing)
}

/// The standing tile up to `tiles` steps toward `to`, walking the ground
/// from `at`, each step the neighbour nearest `to`, onto it where it gets
/// that far; `None` when not even the first step closes on it.
pub fn onto(map: &Map, at: Qrz, to: Qrz, tiles: usize, leash: Option<Leash>) -> Option<Qrz> {
    let mut ground = map.stood(at)?;
    for _ in 0..tiles {
        let Some(next) = open(map, ground)
            .min_by_key(|floor| floor.flat_distance(&to))
            .filter(|floor| floor.flat_distance(&to) < ground.flat_distance(&to))
            .filter(|&floor| Leash::holds(leash, floor))
        else {
            break;
        };
        ground = next;
    }
    let landing = ground + Qrz::Z;
    (landing != at).then_some(landing)
}

/// The standing tile up to `steps` steps round `center` from `at`, walking
/// the ground along the ring at `to`'s distance the shorter way toward `to`
/// (`Qrz::circling`), stopping there or where the ground or its `leash`
/// does; `None` when not even the first step can be taken.
pub fn round(map: &Map, at: Qrz, center: Qrz, to: Qrz, steps: usize, leash: Option<Leash>) -> Option<Qrz> {
    let mut ground = map.stood(at)?;
    for next in center.circling(at, to).into_iter().take(steps) {
        let Some(floor) = open(map, ground)
            .find(|floor| (floor.q, floor.r) == (next.q, next.r))
            .filter(|&floor| Leash::holds(leash, floor))
        else {
            break;
        };
        ground = floor;
    }
    let landing = ground + Qrz::Z;
    (landing != at).then_some(landing)
}

/// Moves `ent` to the standing tile `landing` at once, sliding there on
/// every client over `duration_ms`: round the tile `around` on its ring
/// when given, else the straight way.
pub fn slide(ent: Entity, landing: Qrz, duration_ms: u16, around: Option<Qrz>, commands: &mut Commands, writer: &mut MessageWriter<Do>) {
    let Ok(mut entity) = commands.get_entity(ent) else { return };
    entity.try_insert((Loc::new(landing), Position::at_tile(landing)));
    writer.write(Do { event: GameEvent::Displace { ent, destination: landing, duration_ms, around } });
    writer.write(Do { event: GameEvent::Incremental { ent, component: MessageComponent::Loc(Loc::new(landing)) } });
}

#[cfg(test)]
mod tests {
    use super::*;
    use common_bevy::resources::map::Floor;
    use common_bevy::components::entity_type::{decorator::Decorator, EntityType};

    fn flat() -> Map {
        let map = Map::new(qrz::Map::new(1.0, 0.8));
        for q in -12..=12 {
            for r in -12..=12 {
                map.insert(Qrz { q, r, z: 0 }, EntityType::Decorator(default()));
            }
        }
        map
    }

    #[test]
    fn a_leap_away_opens_the_distance_and_stops_where_the_ground_does() {
        let map = flat();
        let from = Qrz { q: 0, r: 0, z: 1 };
        let at = Qrz { q: 1, r: 0, z: 1 };
        let landing = away(&map, at, from, 4, None).unwrap();
        assert_eq!(landing.flat_distance(&from), 5, "four tiles further off");
        assert_eq!(landing.z, 1, "standing on the ground");
        let edge = away(&map, at, from, 40, None).unwrap();
        assert!(edge.flat_distance(&from) <= 24, "no further than the ground runs");
        assert_eq!(away(&map, edge, from, 3, None), None, "at the edge, nowhere further to go");

        // It follows the line from its target, whichever side that stands on
        for side in from.ring(1) {
            let landing = away(&map, from, side, 4, None).unwrap();
            assert_eq!(landing - from, (from - side) * 4, "straight on from {side:?}");
        }
        assert!(away(&map, from, Qrz { z: 5, ..from }, 4, None).is_some(), "off its target's own tile, some way");
    }

    /// A leap from under a roof walks the floor under it and lands
    /// there, never on the ground over the rock.
    #[test]
    fn a_leap_under_a_roof_lands_on_the_floor() {
        let map = flat();
        for q in -12..=12 {
            for r in -12..=12 {
                map.insert_under(q, r, Floor { ground: (-15).into(), roof: (-8).into(), water: None }, EntityType::Decorator(default()));
            }
        }
        let from = Qrz { q: 0, r: 0, z: -14 };
        let at = Qrz { q: 1, r: 0, z: -14 };
        for landing in [away(&map, at, from, 4, None), toward(&map, at, Qrz { q: 6, r: 0, z: -14 }, 3, None), onto(&map, at, Qrz { q: 4, r: 0, z: -14 }, 3, None), round(&map, at, from, Qrz { q: 0, r: 1, z: -14 }, 2, None)] {
            assert_eq!(landing.expect("the floor runs on").z, -14, "standing on the floor");
        }
        assert_eq!(away(&map, Qrz { z: 1, ..at }, Qrz { z: 1, ..from }, 4, None).unwrap().z, 1, "and on the ground from the ground");
    }

    /// Whatever a skill does with it, a move stops at a wall as a walk
    /// does: it goes no further than the tile before, or round the wall's
    /// end where one step is as near as another.
    #[test]
    fn a_move_stops_at_a_tile_that_is_full() {
        let map = flat();
        let boulders = (0..7).fold(Decorator::default(), |tile, slot| Decorator { cover: tile.cover.with_boulder(slot), is_solid: true });
        for r in -12..=12 {
            map.insert(Qrz { q: 3, r, z: 0 }, EntityType::Decorator(boulders));
        }
        assert!(is_full(&map, Qrz { q: 3, r: 0, z: 0 }), "a wall");
        let (from, at) = (Qrz { q: 0, r: 0, z: 1 }, Qrz { q: 1, r: 0, z: 1 });
        let beyond = Qrz { q: 6, r: 0, z: 1 };
        for landing in [away(&map, at, from, 4, None), toward(&map, at, beyond, 6, None), onto(&map, at, beyond, 6, None)] {
            assert_eq!(landing.expect("one step to the wall").q, 2);
        }
        let ring = round(&map, Qrz { q: 2, r: 0, z: 1 }, from, Qrz { q: -2, r: 0, z: 1 }, 6, None);
        assert_eq!(ring.unwrap().flat_distance(&from), 2, "round a foe on this side of it, nothing is in the way");
        assert_eq!(away(&map, Qrz { q: 2, r: 0, z: 1 }, from, 4, None), None, "against it, nowhere to go");
    }

    #[test]
    fn a_move_stops_at_the_last_tile_inside_its_leash() {
        let map = flat();
        let den = Qrz { q: 0, r: 0, z: 1 };
        let leash = Some(Leash { den, reach: 5 });
        let at = Qrz { q: 3, r: 0, z: 1 };
        let within = Qrz { q: 1, r: 0, z: 1 };

        let landing = away(&map, at, within, 6, leash).unwrap();
        assert_eq!(landing.flat_distance(&den), 5, "a leap clear stops where its leash does");
        assert_eq!(away(&map, landing, within, 6, leash), None, "and from there leads nowhere further out");
        assert_eq!(away(&map, at, within, 6, None).unwrap().flat_distance(&den), 9, "with no leash it runs its length");

        let beyond = Qrz { q: 11, r: 0, z: 1 };
        assert_eq!(toward(&map, at, beyond, 6, leash).unwrap().flat_distance(&den), 5, "a dive at one outside it stops short");
        assert_eq!(toward(&map, landing, within, 6, leash).unwrap().flat_distance(&within), 1, "a dive back inside is whole");
    }

    #[test]
    fn a_leap_toward_closes_and_stops_beside() {
        let map = flat();
        let at = Qrz { q: 0, r: 0, z: 1 };
        let far = Qrz { q: 10, r: 0, z: 1 };
        let landing = toward(&map, at, far, 4, None).unwrap();
        assert_eq!(landing.flat_distance(&far), 6, "four tiles closer");
        let beside = toward(&map, at, far, 20, None).unwrap();
        assert_eq!(beside.flat_distance(&far), 1, "never onto it");
        assert_eq!(toward(&map, beside, far, 3, None), None, "beside it, no closer to go");
    }
}
