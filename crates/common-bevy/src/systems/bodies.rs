//! What a body in a fight shuts to the other side: its tile, to their feet,
//! their targeting and their blows. A friend goes and strikes past it as if
//! it were not there. So a line of bodies is a wall to its foes, and what
//! stands behind it is out of their reach until the line has a gap.
//!
//! A body shuts its tile ([`holds`]) while it lives, is in combat and is not
//! under a glider. To feet the tile is closed by [`Shut`], which the physics
//! takes with its input as it takes the ground from the `Map`; to targeting
//! and to a blow by [`Held::hider`].

use std::collections::HashMap;

use bevy::prelude::*;
use qrz::Qrz;

use crate::{
    components::{behaviour::Side, resources::{CombatState, Health}, Air, AirTime, Loc},
    plugins::nntree::NNTree,
    resources::map::Map,
};

/// How far about a body the tiles shut to it are read, in tiles: further
/// than any piece of time carries one.
pub const ABOUT: u32 = 4;

/// How high over the level of a shut tile feet pass over the body in it, in
/// world units: over what a jump from the same level rises, so none clears
/// a body from beside it, and a glide does.
pub const CLEAR_OF: f32 = 4.0;

/// How many levels a body stands over the level it stands on, for a line to
/// pass over its head.
const HEAD: f32 = 1.5;

/// The tiles about one that are shut to a body there: none of them may it
/// enter, and any it is in it may leave. Small enough to be kept with every
/// piece of a player's input, so a replay runs each on what was shut then.
#[derive(Clone, Component, Copy, Debug, Default, PartialEq)]
pub struct Shut {
    /// The column they are about
    about: (i32, i32),
    /// A bit to each tile within [`ABOUT`] of it ([`bit`])
    tiles: u64,
}

/// The bit of `Shut::tiles` for the tile `(q, r)` off its middle, row by
/// row; None past [`ABOUT`].
fn bit(q: i32, r: i32) -> Option<u32> {
    let n = ABOUT as i32;
    if qrz::hex_distance((q, r), (0, 0)) > n {
        return None;
    }
    let row = r + n;
    let before = if row <= n { row * (n + 1) + row * (row - 1) / 2 } else { 3 * n * (n + 1) + 1 - (2 * n + 1 - row) * (n + 1) - (2 * n + 1 - row) * (2 * n - row) / 2 };
    Some((before + q - (-n).max(-n - r)) as u32)
}

impl Shut {
    /// Nothing shut
    pub const NONE: Shut = Shut { about: (0, 0), tiles: 0 };

    /// Those of `held` within [`ABOUT`] of `about`
    pub fn of(about: Qrz, held: impl IntoIterator<Item = Qrz>) -> Self {
        let mut shut = Shut { about: (about.q, about.r), tiles: 0 };
        for tile in held {
            shut.close(tile);
        }
        shut
    }

    fn close(&mut self, tile: Qrz) {
        if let Some(bit) = bit(tile.q - self.about.0, tile.r - self.about.1) {
            self.tiles |= 1 << bit;
        }
    }

    /// Whether the column of `tile` is shut
    pub fn holds(&self, tile: Qrz) -> bool {
        self.tiles != 0 && bit(tile.q - self.about.0, tile.r - self.about.1).is_some_and(|bit| self.tiles & (1 << bit) != 0)
    }

    /// Which of the six tiles beside `tile` are shut, a bit each
    pub fn beside(&self, tile: Qrz) -> u8 {
        qrz::DIRECTIONS.iter().enumerate().fold(0, |beside, (i, &d)| beside | (self.holds(tile + d) as u8) << i)
    }
}

/// Whether a body shuts the tile it is on.
pub fn holds(combat: Option<&CombatState>, health: Option<&Health>, air: Option<&AirTime>) -> bool {
    combat.is_some_and(|combat| combat.in_combat)
        && health.is_some_and(|health| health.state > 0.0)
        && air.is_none_or(|air| air.state != Air::Gliding)
}

/// Every body that shuts its tile, by its column: who it is, where it
/// stands and whose side it is on ([`hold`]). What shuts a tile is read
/// here and nowhere else.
#[derive(Default, Resource)]
pub struct Held(HashMap<(i32, i32), Vec<(Entity, Loc, Side)>>);

impl Held {
    /// The bodies shut to one of `side` in the column of `tile`
    fn on(&self, tile: Qrz, side: Side) -> impl Iterator<Item = (Entity, Loc)> + '_ {
        self.0.get(&(tile.q, tile.r)).into_iter().flatten()
            .filter(move |(_, _, theirs)| side.is_hostile_to(*theirs))
            .map(|&(ent, at, _)| (ent, at))
    }

    /// Whether a body shuts the tile a thing at `at` stands on to one of
    /// `side`
    pub fn shuts(&self, at: Qrz, side: Side, map: &Map) -> bool {
        self.on(at, side).any(|(_, loc)| meets(at.z, loc, map))
    }

    /// The tiles shut to one of `side` at `at`: those a body stands on the
    /// floor of that it would come to there
    pub fn about(&self, at: Qrz, side: Side, map: &Map) -> Shut {
        if self.0.is_empty() {
            return Shut::of(at, []);
        }
        let shuts = |tile: &Qrz| self.on(*tile, side).any(|(_, loc)| meets(at.z, loc, map));
        Shut::of(at, (0..=ABOUT).flat_map(|radius| at.ring(radius)).filter(shuts))
    }

    /// The body that hides what stands at `to` from one of `side` at
    /// `from`: the nearest on the line between them. None where the line is
    /// clear.
    pub fn hider(&self, from: Loc, to: Loc, side: Side) -> Option<Entity> {
        if self.0.is_empty() {
            return None;
        }
        hider(from, to, |tile| self.on(tile, side).next())
    }
}

/// Whether one at level `z` that came to the column of a body at `loc`
/// would come to the floor that body stands on. The floors are compared and
/// never the levels: on a slope a body's feet round to a level of their own.
fn meets(z: i32, loc: Loc, map: &Map) -> bool {
    map.stood(Qrz { z, ..*loc }) == map.stood(*loc)
}

/// The body that hides what stands at `to` from an eye at `from`, by whose
/// body shuts each column as `held` has it: the first the straight line
/// between them runs over and not over the head of. Along the edge two
/// tiles share it runs between their bodies, and is shut only by both.
pub fn hider(from: Loc, to: Loc, held: impl Fn(Qrz) -> Option<(Entity, Loc)>) -> Option<Entity> {
    let span = from.flat_distance(&to);
    from.between(*to).into_iter().enumerate().find_map(|(k, (tile, beside))| {
        let line = from.z as f32 + (to.z - from.z) as f32 * (k + 1) as f32 / span as f32;
        let shuts = |tile: Qrz| held(tile).filter(|(_, at)| line < at.z as f32 + HEAD);
        let (hides, _) = shuts(tile)?;
        beside.is_none_or(|beside| shuts(beside).is_some()).then_some(hides)
    })
}

/// Finds every body that shuts its tile, afresh each frame, and has each
/// foe near one know it ([`Shut`]). It is read round the bodies that do, so
/// what no fight is near costs nothing.
pub fn hold(
    bodies: Query<(Entity, &Loc, &Side, Option<&CombatState>, Option<&Health>, Option<&AirTime>)>,
    mut kept: Query<(Entity, &Loc, &Side, &mut Shut)>,
    mut held: ResMut<Held>,
    nntree: Res<NNTree>,
    map: Res<Map>,
) {
    held.0.clear();
    for (ent, &at, &side, ..) in bodies.iter().filter(|(_, _, _, combat, health, air)| holds(*combat, *health, *air)) {
        held.0.entry((at.q, at.r)).or_default().push((ent, at, side));
    }
    let mut found: HashMap<Entity, Shut> = default();
    for &(_, at, side) in held.0.values().flatten() {
        for near in nntree.within_tiles(at, 2 * ABOUT as i64) {
            let Ok((_, &theirs, other, _)) = kept.get(near.ent) else { continue };
            if side.is_hostile_to(*other) && meets(theirs.z, at, &map) {
                found.entry(near.ent).or_insert_with(|| Shut::of(*theirs, [])).close(*at);
            }
        }
    }
    for (ent, _, _, mut kept) in &mut kept {
        kept.set_if_neq(found.get(&ent).copied().unwrap_or_default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: Qrz = Qrz { q: 7, r: -12, z: 3 };

    fn tiles(radius: u32) -> Vec<Qrz> {
        (0..=radius).flat_map(|radius| HERE.ring(radius)).collect()
    }

    #[test]
    fn each_tile_about_a_body_has_a_bit_of_its_own() {
        let bits: std::collections::HashSet<u32> = tiles(ABOUT).into_iter().map(|tile| bit(tile.q - HERE.q, tile.r - HERE.r).unwrap()).collect();
        assert_eq!(bits.len(), 61);
        assert!(bits.iter().all(|&bit| bit < 61));
        for tile in tiles(ABOUT) {
            let shut = Shut::of(HERE, [tile]);
            assert_eq!(tiles(ABOUT + 2).into_iter().filter(|&other| shut.holds(other)).collect::<Vec<_>>(), vec![tile]);
        }
        assert!(!Shut::NONE.holds(Qrz::default()));
    }

    /// The body, by its place in `bodies`, that hides what is at `to` from
    /// `(0, 0)` at level `z`
    fn hides(z: i32, to: Qrz, bodies: &[Qrz]) -> Option<usize> {
        let ent = |i: usize| Entity::from_raw_u32(i as u32 + 1).unwrap();
        hider(Loc::new(Qrz { q: 0, r: 0, z }), Loc::new(to), |tile| {
            bodies.iter().position(|body| body.flat_distance(&tile) == 0).map(|i| (ent(i), Loc::new(bodies[i])))
        }).map(|hides| (0..bodies.len()).find(|&i| ent(i) == hides).unwrap())
    }

    #[test]
    fn a_line_of_bodies_hides_what_is_behind_it_and_a_gap_does_not() {
        let at = |q: i32, r: i32| Qrz { q, r, z: 0 };
        // Three abreast across the way along q
        let line = [at(2, -1), at(2, 0), at(1, 1)];
        assert_eq!(hides(0, at(4, 0), &line), Some(1), "straight behind the middle one");
        assert_eq!(hides(0, at(4, 0), &[line[0], line[2]]), None, "through the gap it left");
        assert_eq!(hides(0, at(2, 0), &line), None, "the line itself is in sight");
        assert_eq!(hides(0, at(3, 0), &[at(1, 0), at(2, 0)]), Some(0), "by the nearest of two");
    }

    #[test]
    fn a_line_between_two_bodies_is_shut_only_by_both() {
        let at = |q: i32, r: i32| Qrz { q, r, z: 0 };
        assert!(hides(0, at(1, 1), &[at(1, 0), at(0, 1)]).is_some());
        assert_eq!(hides(0, at(1, 1), &[at(1, 0)]), None);
    }

    /// Standing low on a sloping tile a body's level is under what it is in the
    /// middle, and it has that tile shut as well; on another floor of the
    /// column it has not.
    #[test]
    fn a_body_shuts_the_floor_it_stands_on_whatever_level_its_feet_round_to() {
        use crate::components::entity_type::{decorator::Decorator, EntityType};
        let map = Map::new(qrz::Map::new(1.0, 0.8));
        for q in -3..=3 {
            map.insert(Qrz { q, r: 0, z: 5 }, EntityType::Decorator(Decorator::default()));
        }
        for level in [5, 6] {
            let mut held = Held::default();
            held.0.insert((1, 0), vec![(Entity::from_raw_u32(1).unwrap(), Loc::new(Qrz { q: 1, r: 0, z: level }), Side::WILD)]);
            let shut = held.about(Qrz { q: 0, r: 0, z: 6 }, Side::PLAYERS, &map);
            assert_eq!(shut.beside(Qrz { q: 0, r: 0, z: 6 }).count_ones(), 1, "its feet at {level}");
            assert!(held.shuts(Qrz { q: 1, r: 0, z: 6 }, Side::PLAYERS, &map) && !held.shuts(Qrz { q: 1, r: 0, z: 6 }, Side::WILD, &map));
        }
    }

    #[test]
    fn from_higher_ground_a_near_head_is_seen_over() {
        let (body, behind) = (Qrz { q: 1, r: 0, z: 0 }, Qrz { q: 4, r: 0, z: 0 });
        assert!(hides(0, behind, &[body]).is_some());
        assert_eq!(hides(4, behind, &[body]), None);
        assert!(hides(4, behind, &[Qrz { q: 3, r: 0, z: 0 }]).is_some(), "but not one it stands close behind");
    }
}
