use bevy::prelude::*;
use common::body::Frame;

use crate::{
    components::{heading::{Course, Heading, HEADING_SLOTS}, position::Position, Air, Turn},
    resources::map::*,
    settings::Settings,
    systems::{bodies::Shut, movement},
};

/// Bearings short of its goal an NPC walks at: this near, it walks while it
/// finishes the turn; further, it turns on the spot.
pub const WALK_ARC: u8 = 3;

/// Bearings short of its goal a body that clings goes on at, for it comes round
/// as it goes: as far as to a side.
pub const ROUND_ARC: u8 = HEADING_SLOTS / 4;

/// How much ground a body that clings covers for each bearing it comes round:
/// what takes it round a tile, in by the middle of one side and out by that of
/// the next but one, a sixth of a circle.
const ROUND: f32 = 1.5 * common::grid::HEX_RADIUS * std::f32::consts::TAU / HEADING_SLOTS as f32;

/// How an NPC moves while it steers: as a player holding no key, Up, or Down.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Walk {
    Still,
    Forward,
    /// Away from what it faces, at `movement::BACK_PACE`
    Backward,
}

/// Advance an NPC by `dt` milliseconds as a player's keys would carry it,
/// through `movement::calculate_movement`, the canonical physics: the
/// heading in `turn` steps toward `goal` on the turn clock `turn` carries,
/// no faster than a held turn key at its `pace`, which an NPC, never
/// mounted, turns at as it walks, and stops there; the NPC takes its
/// `walk` only while the heading is within [`WALK_ARC`] of the goal, so
/// running from what it faces costs the turn. One that clings
/// ([`movement::clings`]) cannot turn where it stands without its body lying
/// otherwise: it comes round by the ground it covers, whatever its pace, a tile
/// for each sixth of a circle, and walks within [`ROUND_ARC`] of the goal. On
/// four legs its body is laid out as `frame` (`MovementInput::frame`), its
/// trunk trailing in `turn`; it
/// floats at `draft` (`MovementInput::draft`), and the tiles in `shut` are
/// closed to it. Returns the new offset from `position.tile` and the new
/// airborne state.
#[allow(clippy::too_many_arguments)]
pub fn steer(
    position: Position,
    turn: &mut Turn,
    goal: Heading,
    walk: Walk,
    airtime: Air,
    movement_speed: f32,
    pace: f32,
    frame: Option<Frame>,
    draft: f32,
    shut: Shut,
    dt: i16,
    map: &Map,
    settings: &Settings,
) -> (Vec3, Air) {
    let (mut position, mut airtime, mut left) = (position, airtime, dt);
    let clings = walk != Walk::Still && movement::clings(frame.as_ref());
    let (arc, turn_pace) = if clings { (ROUND_ARC, pace * movement_speed * movement::TURN_REPEAT_MS as f32 / ROUND) } else { (WALK_ARC, pace) };
    let interval = movement::turn_interval_ms(turn_pace);
    while left > 0 {
        let (way, steps) = turn.heading.turn_toward(goal);
        let stepping = steps > 0 && interval.is_some_and(|interval| turn.since_step_ms >= interval);
        // A slice ends before the step after this one, so the heading stops at the goal.
        let slice = match (steps, interval) {
            (0, _) | (_, None) => left,
            (_, Some(interval)) if stepping => left.min(interval as i16),
            (_, Some(interval)) => left.min((interval - turn.since_step_ms) as i16),
        };
        let facing = steps - stepping as u8;
        let output = movement::calculate_movement(movement::MovementInput {
            position,
            heading: turn.heading,
            course: match walk {
                Walk::Forward if facing <= arc => Some(Course::AHEAD),
                Walk::Backward if facing <= arc => Some(Course::BACK),
                _ => None,
            },
            turn: if stepping { way } else { 0 },
            since_step_ms: turn.since_step_ms,
            airtime,
            movement_speed,
            pace,
            turn_pace,
            collides: false,
            frame,
            trunk: turn.trunk,
            draft,
            shut,
            sprint_ms: 0,
            keeps: 1.0, halts: false,
            momentum: None, carry: default(),
            afoot: None,
            settings: *settings,
        }, slice, map);
        position.offset = output.position.offset;
        airtime = output.airtime;
        turn.heading = output.heading;
        turn.since_step_ms = output.since_step_ms;
        turn.trunk = output.trunk;
        left -= slice;
    }
    (position.offset, airtime)
}

#[cfg(test)]
mod tests {
    use super::*;
    use qrz::Qrz;
    use crate::components::entity_type::{decorator::Decorator, EntityType};
    use crate::systems::movement::{JUMP_DURATION_MS, MOVEMENT_SPEED};
    use crate::components::heading::HEADING_SLOTS;

    fn create_test_map() -> Map {
        let map = Map::new(qrz::Map::new(1.0, 0.8));
        let ground = EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false });
        for q in -3..=3 {
            for r in -3..=3 {
                map.insert(Qrz { q, r, z: 0 }, ground);
            }
        }
        map
    }

    /// An NPC already facing its goal, rested, for `dt`.
    #[allow(clippy::too_many_arguments)]
    fn apply(position: Position, heading: Heading, walk: bool, airtime: Air, movement_speed: f32, dt: i16, map: &Map) -> (Vec3, Air) {
        let mut turn = Turn { heading, ..Turn::default() };
        steer(position, &mut turn, heading, if walk { Walk::Forward } else { Walk::Still }, airtime, movement_speed, 1.0, None, f32::INFINITY, Shut::NONE, dt, map, &Settings::default())
    }

    fn standing() -> Position {
        Position::at_tile(Qrz { q: 0, r: 0, z: 1 })
    }

    fn high_up() -> Position {
        Position::new(Qrz { q: 0, r: 0, z: 1 }, Vec3::new(0.0, 5.0, 0.0))
    }

    /// A fall gathers speed: an older fall drops further over the same
    /// time, and a fall's age counts on.
    #[test]
    fn a_fall_gathers_speed() {
        let map = create_test_map();
        let (fresh, _) = apply(high_up(), Heading::NORTH, false, Air::Falling(0), MOVEMENT_SPEED, 125, &map);
        let (old, airtime) = apply(high_up(), Heading::NORTH, false, Air::Falling(100), MOVEMENT_SPEED, 125, &map);
        assert!(fresh.y < 5.0, "a fresh fall drops: {}", fresh.y);
        assert!(old.y < fresh.y, "an older fall drops further: {} vs {}", old.y, fresh.y);
        assert_eq!(airtime, Air::Falling(225));
    }

    #[test]
    fn jump_ascends_and_counts_down() {
        let map = create_test_map();
        let half = JUMP_DURATION_MS / 2;
        let (midway, airtime) = apply(standing(), Heading::NORTH, false, Air::Rising(JUMP_DURATION_MS), MOVEMENT_SPEED, half, &map);
        assert_eq!(airtime, Air::Rising(JUMP_DURATION_MS - half));
        let (top, airtime) = apply(standing(), Heading::NORTH, false, Air::Rising(JUMP_DURATION_MS), MOVEMENT_SPEED, JUMP_DURATION_MS, &map);
        assert_eq!(airtime, Air::Falling(0));
        let expected = movement::rise(JUMP_DURATION_MS as f32);
        assert!((top.y - expected).abs() < 0.01, "a jump tops out at its rise: {} vs {expected}", top.y);
        assert!(midway.y > top.y - midway.y, "it climbs less as it goes: {} then {}", midway.y, top.y - midway.y);
    }

    #[test]
    fn past_the_apex_the_entity_falls() {
        let map = create_test_map();
        let start = Position::new(Qrz { q: 0, r: 0, z: 1 }, Vec3::new(0.0, 2.0, 0.0));
        let (offset, airtime) = apply(start, Heading::NORTH, false, Air::Falling(0), MOVEMENT_SPEED, 125, &map);
        assert!(matches!(airtime, Air::Falling(age) if age > 0), "{airtime:?}");
        assert!(offset.y < 2.0);
    }

    #[test]
    fn the_air_always_runs_on() {
        let map = create_test_map();
        let start = Position::new(Qrz { q: 0, r: 0, z: 1 }, Vec3::new(0.0, 10.0, 0.0));
        for age in [0, 100, 500] {
            let (_, airtime) = apply(start, Heading::NORTH, false, Air::Falling(age), MOVEMENT_SPEED, 125, &map);
            assert!(matches!(airtime, Air::Falling(after) if after > age), "a fall of {age} to {airtime:?}");
        }
        for left in [50, 125, 200] {
            let (_, airtime) = apply(start, Heading::NORTH, false, Air::Rising(left), MOVEMENT_SPEED, 125, &map);
            assert!(matches!(airtime, Air::Falling(_)) || matches!(airtime, Air::Rising(after) if after < left), "a rise of {left} to {airtime:?}");
        }
    }

    #[test]
    fn idle_stays_and_moving_travels_the_heading() {
        let map = create_test_map();
        let (idle, _) = apply(standing(), Heading::from_degrees(90.0), false, Air::Grounded, MOVEMENT_SPEED, 125, &map);
        assert!(idle.xz().length() < 1e-6, "{idle:?}");
        let (moved, _) = apply(standing(), Heading::from_degrees(90.0), true, Air::Grounded, MOVEMENT_SPEED, 125, &map);
        assert!(moved.x > 0.0 && moved.z.abs() < 1e-4, "east is +x: {moved:?}");
    }

    #[test]
    fn a_step_is_bounded_by_speed_and_time() {
        let map = create_test_map();
        let (moved, _) = apply(standing(), Heading::from_slot(11), true, Air::Grounded, MOVEMENT_SPEED, 125, &map);
        assert!(moved.xz().length() <= MOVEMENT_SPEED * 125.0 + 1e-4);
    }

    #[test]
    fn running_from_what_it_faces_costs_the_turn() {
        let map = create_test_map();
        let mut turn = Turn::default();
        let (moved, _) = steer(standing(), &mut turn, Heading::NORTH.reversed(), Walk::Forward, Air::Grounded, MOVEMENT_SPEED, 1.0, None, f32::INFINITY, Shut::NONE, 125, &map, &Settings::default());
        assert!(moved.xz().length() < 1e-6, "turns on the spot: {moved:?}");
        assert_ne!(turn.heading, Heading::NORTH, "and has begun to turn");
    }

    #[test]
    fn an_npc_turns_no_faster_than_a_held_key() {
        let map = create_test_map();
        for dt in [1, 79, 80, 81, 400, 1000] {
            let mut turn = Turn::default();
            steer(standing(), &mut turn, Heading::NORTH.reversed(), Walk::Still, Air::Grounded, MOVEMENT_SPEED, 1.0, None, f32::INFINITY, Shut::NONE, dt, &map, &Settings::default());
            let held = movement::calculate_movement(movement::MovementInput {
                position: standing(), heading: Heading::NORTH, course: None, turn: 1,
                since_step_ms: Turn::default().since_step_ms, airtime: Air::Grounded, movement_speed: MOVEMENT_SPEED, pace: 1.0, turn_pace: 1.0, collides: false, frame: None, trunk: 0.0, draft: f32::INFINITY, shut: Shut::NONE, sprint_ms: 0, keeps: 1.0, halts: false, momentum: None, carry: default(), afoot: None, settings: Settings::default(),
            }, dt, &map);
            let goal_steps = HEADING_SLOTS / 2;
            assert_eq!(turn.heading.slot(), held.heading.slot().min(goal_steps), "after {dt}ms, stopping at the goal");
        }
    }

    /// A slowed NPC turns no faster than a slowed key, and a rooted one not
    /// at all, as a player does.
    #[test]
    fn an_npc_turns_at_its_pace() {
        let map = create_test_map();
        for (pace, dt) in [(0.5, 400), (0.5, 1000), (0.0, 1000)] {
            let mut turn = Turn::default();
            steer(standing(), &mut turn, Heading::NORTH.reversed(), Walk::Still, Air::Grounded, MOVEMENT_SPEED, pace, None, f32::INFINITY, Shut::NONE, dt, &map, &Settings::default());
            let held = movement::calculate_movement(movement::MovementInput {
                position: standing(), heading: Heading::NORTH, course: None, turn: 1,
                since_step_ms: Turn::default().since_step_ms, airtime: Air::Grounded, movement_speed: MOVEMENT_SPEED, pace, turn_pace: pace, collides: false, frame: None, trunk: 0.0, draft: f32::INFINITY, shut: Shut::NONE, sprint_ms: 0, keeps: 1.0, halts: false, momentum: None, carry: default(), afoot: None, settings: Settings::default(),
            }, dt, &map);
            assert_eq!(turn.heading.slot(), held.heading.slot().min(HEADING_SLOTS / 2), "pace {pace}, after {dt}ms");
        }
    }

    #[test]
    fn the_turn_stops_at_the_goal_and_the_walk_follows() {
        let map = create_test_map();
        let east = Heading::from_degrees(90.0);
        let mut turn = Turn::default();
        let (moved, _) = steer(standing(), &mut turn, east, Walk::Forward, Air::Grounded, MOVEMENT_SPEED, 1.0, None, f32::INFINITY, Shut::NONE, 1000, &map, &Settings::default());
        assert_eq!(turn.heading, east);
        assert!(Heading::from_world_dir(moved.xz()).is_some_and(|went| went.turn_toward(east).1 <= WALK_ARC), "walked toward the goal: {moved:?}");
    }

    #[test]
    fn backing_away_keeps_the_facing_and_gives_ground_slower() {
        let map = create_test_map();
        let east = Heading::from_degrees(90.0);
        let mut turn = Turn { heading: east, ..Turn::default() };
        let (backed, _) = steer(standing(), &mut turn, east, Walk::Backward, Air::Grounded, MOVEMENT_SPEED, 1.0, None, f32::INFINITY, Shut::NONE, 125, &map, &Settings::default());
        let (walked, _) = apply(standing(), east, true, Air::Grounded, MOVEMENT_SPEED, 125, &map);
        assert_eq!(turn.heading, east, "still faces the goal");
        assert!(backed.xz().dot(east.to_world_dir()) < 0.0, "gave ground: {backed:?}");
        assert!(backed.xz().length() < walked.xz().length(), "slower than walking");
    }

    /// A wild creature pressed on at what bars its way, jumping each time
    /// it stands on the ground: the tile it comes to within three seconds,
    /// a server's tick at a time.
    fn hops(map: &Map, rises: i16) -> Qrz {
        let east = Heading::from_degrees(90.0);
        let (mut position, mut airtime) = (standing(), Air::Grounded);
        for _ in 0..24 {
            if airtime.grounded() {
                airtime = Air::Rising(rises);
            }
            (position.offset, airtime) = apply(position, east, true, airtime, MOVEMENT_SPEED, 125, map);
            position.rebase(position.reached(map), map);
        }
        position.tile
    }

    /// Ground the way east of the origin, each tile's level and cover as
    /// `lies` says.
    fn eastward(lies: impl Fn(i32) -> (i32, common::Cover)) -> Map {
        let map = Map::new(qrz::Map::new(1.0, common::grid::RISE));
        for q in -3..=30 {
            for r in -18..=6 {
                let (z, cover) = lies(q);
                map.insert(Qrz { q, r, z }, EntityType::Decorator(Decorator { cover, is_solid: true }));
            }
        }
        map
    }

    #[test]
    fn a_bound_tops_three_levels_and_a_players_jump_two() {
        for (ledge, jumped, bounded) in [(2, true, true), (3, false, true), (4, false, false)] {
            let map = eastward(|x| (if x >= 2 { ledge } else { 0 }, common::Cover::NONE));
            for (rises, tops) in [(JUMP_DURATION_MS, jumped), (movement::BOUND_DURATION_MS, bounded)] {
                assert_eq!(hops(&map, rises).z > ledge, tops, "a rise of {rises} ms and a ledge of {ledge}");
            }
        }
    }

    /// Over a blockade a wild creature comes down past it or in it, and
    /// goes on either way.
    #[test]
    fn a_bound_goes_over_a_blockade_and_on() {
        let blockade = common::building::Construct { kind: common::building::Kind::Blockade, of: common::Material::Hardwood }.raised(common::Cover::NONE).unwrap();
        let map = eastward(|x| (0, if x == 2 { blockade } else { common::Cover::NONE }));
        let at = hops(&map, movement::BOUND_DURATION_MS);
        assert!(at.q > 3, "it came only to {at:?}");
        let (on_foot, _) = apply(standing(), Heading::from_degrees(90.0), true, Air::Grounded, MOVEMENT_SPEED, 3000, &map);
        assert!(on_foot.x < 3.0, "on foot it is barred short of the tile, at {on_foot}");
    }
}
