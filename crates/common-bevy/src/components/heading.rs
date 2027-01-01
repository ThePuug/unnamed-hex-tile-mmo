//! A compass bearing in fixed steps: the direction an entity travels and,
//! after it stops, the direction it faces.

use bevy::prelude::*;
use common::exact::Exact;
use qrz::Qrz;
use serde::{Deserialize, Serialize};


/// Bearings a heading can take, evenly spaced around the compass. A multiple
/// of six, so every tile-to-tile bearing of the hex grid is a heading.
pub const HEADING_SLOTS: u8 = 24;

/// Degrees between adjacent headings.
pub const SLOT_DEGREES: f32 = 360.0 / HEADING_SLOTS as f32;

/// The six tile-to-tile directions on the flat-top grid, clockwise from
/// north.
const HEX_DIRS: [Qrz; 6] = [
    Qrz { q: 0, r: -1, z: 0 },
    Qrz { q: 1, r: -1, z: 0 },
    Qrz { q: 1, r: 0, z: 0 },
    Qrz { q: 0, r: 1, z: 0 },
    Qrz { q: -1, r: 1, z: 0 },
    Qrz { q: -1, r: 0, z: 0 },
];

/// A compass bearing clockwise from north in steps of [`SLOT_DEGREES`].
/// Movement travels along it; combat reads it as the facing. The six
/// tile-to-tile bearings of the flat-top grid are every fourth slot from
/// north.
#[derive(Clone, Component, Copy, Debug, Default, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(try_from = "u8", into = "u8")]
pub struct Heading(u8);

impl From<Heading> for u8 {
    fn from(heading: Heading) -> u8 {
        heading.0
    }
}

/// What is no bearing does not read off the wire.
impl TryFrom<u8> for Heading {
    type Error = &'static str;

    fn try_from(slot: u8) -> Result<Self, Self::Error> {
        if slot < HEADING_SLOTS { Ok(Heading(slot)) } else { Err("no such heading") }
    }
}

/// The unit direction in the ground plane, as (x, z), of a `bearing` in
/// radians clockwise from north.
pub fn world_dir(bearing: f32) -> Vec2 {
    Vec2::new(bearing.sine(), -bearing.cosine())
}

impl Heading {
    pub const NORTH: Heading = Heading(0);

    pub fn from_slot(slot: u8) -> Self {
        Heading(slot % HEADING_SLOTS)
    }

    pub fn slot(self) -> u8 {
        self.0
    }

    pub fn degrees(self) -> f32 {
        self.0 as f32 * SLOT_DEGREES
    }

    /// The nearest heading to a bearing in degrees clockwise from north.
    pub fn from_degrees(degrees: f32) -> Self {
        let slot = (degrees.rem_euclid(360.0) / SLOT_DEGREES).round() as u8;
        Heading(slot % HEADING_SLOTS)
    }

    /// This heading turned clockwise by `slots` (counter-clockwise if negative).
    pub fn turned(self, slots: i32) -> Self {
        Heading((self.0 as i32 + slots).rem_euclid(HEADING_SLOTS as i32) as u8)
    }

    pub fn reversed(self) -> Self {
        self.turned(HEADING_SLOTS as i32 / 2)
    }

    /// The way to turn toward `goal`, 1 clockwise or -1 counter-clockwise,
    /// and the fewest steps it takes; `(0, 0)` at the goal. The opposite
    /// heading is reached clockwise.
    pub fn turn_toward(self, goal: Heading) -> (i8, u8) {
        match (goal.0 as i32 - self.0 as i32).rem_euclid(HEADING_SLOTS as i32) as u8 {
            0 => (0, 0),
            clockwise if clockwise <= HEADING_SLOTS / 2 => (1, clockwise),
            clockwise => (-1, HEADING_SLOTS - clockwise),
        }
    }

    pub fn radians(self) -> f32 {
        self.degrees().to_radians()
    }

    /// Unit direction in the ground plane as (x, z): north is -z, east is +x.
    pub fn to_world_dir(self) -> Vec2 {
        world_dir(self.radians())
    }

    /// The heading nearest a ground-plane direction given as (x, z), or None
    /// for a zero vector.
    pub fn from_world_dir(xz: Vec2) -> Option<Self> {
        if xz.length_squared() < 1e-12 {
            return None;
        }
        Some(Self::from_degrees(xz.x.atan2(-xz.y).to_degrees()))
    }

    /// The heading an entity at `offset` from its tile's centre turns to
    /// to face `target`, in world xz from the same centre: the nearest of
    /// the bearings, or None where it stands on the target.
    pub fn facing(offset: Vec2, target: Vec2) -> Option<Self> {
        Self::from_world_dir(target - offset)
    }

    /// The heading from one world point toward another.
    pub fn toward(from: Vec3, to: Vec3) -> Option<Self> {
        Self::from_world_dir((to - from).xz())
    }

    /// The heading from one tile's centre toward another's, or None where
    /// they share a column. The offset is taken on the grid, never between
    /// the two world points: far from the origin those round apart.
    pub fn between(from: Qrz, to: Qrz) -> Option<Self> {
        let offset = to - from;
        (offset.q != 0 || offset.r != 0).then(|| Self::from_hex(offset))
    }

    /// The heading of a hex offset on the flat-top grid, north for zero.
    pub fn from_hex(offset: Qrz) -> Self {
        let x = 1.5 * offset.q as f32;
        let z = 3f32.sqrt() * (offset.q as f32 / 2.0 + offset.r as f32);
        Self::from_world_dir(Vec2::new(x, z)).unwrap_or(Self::NORTH)
    }

    /// The tile-to-tile direction nearest this heading on the flat-top grid.
    pub fn hex_dir(self) -> Qrz {
        HEX_DIRS[self.hex_index()]
    }

    /// The three tile-to-tile directions of the front half: the one nearest
    /// this heading and the one either side of it.
    pub fn front_dirs(self) -> [Qrz; 3] {
        let i = self.hex_index();
        [HEX_DIRS[(i + 5) % 6], HEX_DIRS[i], HEX_DIRS[(i + 1) % 6]]
    }

    fn hex_index(self) -> usize {
        let per = HEADING_SLOTS / 6;
        ((self.0 + per / 2) / per) as usize % 6
    }
}

/// Which way a body goes against the way it faces, in bearings clockwise of
/// its heading: ahead, back, to a side or between two of them. The heading,
/// and so the facing, holds whichever way it goes.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Course(i8);

impl Course {
    pub const AHEAD: Course = Course(0);
    pub const BACK: Course = Course(Course::QUARTER * 2);
    /// Bearings in a quarter turn
    const QUARTER: i8 = HEADING_SLOTS as i8 / 4;

    /// The course that goes `ahead`, 1 or back at -1, and to the `right`, 1
    /// or to the left at -1. None for neither.
    pub fn of(ahead: i8, right: i8) -> Option<Course> {
        match (ahead, right) {
            (0, 0) => None,
            (0, right) => Some(Course(Self::QUARTER * right)),
            (1, right) => Some(Course(Self::QUARTER / 2 * right)),
            (_, 0) => Some(Course::BACK),
            (_, right) => Some(Course((Self::QUARTER + Self::QUARTER / 2) * right)),
        }
    }

    /// The course nearest `way`, a direction in the ground plane, of a body
    /// that faces `heading`: ahead for no direction at all.
    pub fn nearest(heading: Heading, way: Vec2) -> Course {
        let Some(way) = Heading::from_world_dir(way) else { return Course::AHEAD };
        let (turn, steps) = heading.turn_toward(way);
        let eighth = Self::QUARTER / 2;
        Course((steps as i8 + eighth / 2) / eighth * eighth * turn)
    }

    /// The bearing it goes along from `heading`
    pub fn along(self, heading: Heading) -> Heading {
        heading.turned(self.0 as i32)
    }

    /// How far it goes round from ahead, 0 to 1 for straight back
    pub fn aside(self) -> f32 {
        self.0.unsigned_abs() as f32 / Course::BACK.0 as f32
    }

    /// Whether it gives ground: further round than to a side
    pub fn aback(self) -> bool {
        self.0.unsigned_abs() > Self::QUARTER as u8
    }

    /// Whether it goes to a side and neither ahead nor back
    pub fn squarely_aside(self) -> bool {
        self.0.unsigned_abs() == Self::QUARTER as u8
    }

    /// The side it goes to: -1 left, 1 right, 0 for neither
    pub fn side(self) -> i8 {
        if self == Course::BACK { 0 } else { self.0.signum() }
    }
}

impl From<Heading> for Quat {
    /// A bearing runs clockwise seen from above; a Y rotation runs
    /// counter-clockwise, so the angle is negated.
    fn from(heading: Heading) -> Self {
        Quat::from_rotation_y(-heading.degrees().to_radians())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_bearings_are_headings() {
        let hex = [
            (Qrz { q: 0, r: -1, z: 0 }, 0.0),
            (Qrz { q: 1, r: -1, z: 0 }, 60.0),
            (Qrz { q: 1, r: 0, z: 0 }, 120.0),
            (Qrz { q: 0, r: 1, z: 0 }, 180.0),
            (Qrz { q: -1, r: 1, z: 0 }, 240.0),
            (Qrz { q: -1, r: 0, z: 0 }, 300.0),
        ];
        for (offset, degrees) in hex {
            let heading = Heading::from_hex(offset);
            assert_eq!(heading.degrees(), degrees, "{offset:?}");
            assert_eq!(heading.hex_dir(), offset, "{offset:?} round trips");
            assert_eq!(Heading::from_world_dir(heading.to_world_dir()), Some(heading));
        }
    }

    #[test]
    fn turning_toward_takes_the_short_way() {
        let north = Heading::NORTH;
        assert_eq!(north.turn_toward(north), (0, 0));
        assert_eq!(north.turn_toward(Heading::from_slot(3)), (1, 3));
        assert_eq!(north.turn_toward(Heading::from_slot(21)), (-1, 3));
        assert_eq!(north.turn_toward(north.reversed()), (1, HEADING_SLOTS / 2));
        for slot in 0..HEADING_SLOTS {
            let goal = Heading::from_slot(slot);
            let (way, steps) = north.turn_toward(goal);
            assert_eq!(north.turned(way as i32 * steps as i32), goal, "slot {slot}");
        }
    }

    #[test]
    fn slots_wrap_and_turn() {
        assert_eq!(Heading::from_slot(HEADING_SLOTS), Heading::NORTH);
        assert_eq!(Heading::NORTH.turned(-1).slot(), HEADING_SLOTS - 1);
        assert_eq!(Heading::NORTH.reversed().degrees(), 180.0);
        assert_eq!(Heading::from_degrees(359.0), Heading::NORTH);
        assert_eq!(Heading::from_degrees(-90.0).degrees(), 270.0);
    }

    /// The front half is the faced direction and its two neighbours: never
    /// a direction behind, and the same three however the heading leans
    /// within its sixth.
    #[test]
    fn the_front_half_is_three_directions() {
        for slot in 0..HEADING_SLOTS {
            let heading = Heading::from_slot(slot);
            let front = heading.front_dirs();
            assert_eq!(front[1], heading.hex_dir());
            assert!(!front.contains(&heading.reversed().hex_dir()));
            assert!(front.iter().all(|d| HEX_DIRS.contains(d)));
        }
        assert_eq!(
            Heading::NORTH.front_dirs(),
            [Qrz { q: -1, r: 0, z: 0 }, Qrz { q: 0, r: -1, z: 0 }, Qrz { q: 1, r: -1, z: 0 }]
        );
    }

    #[test]
    fn world_dir_rounds_to_nearest_slot() {
        let a = Heading::from_slot(1).to_world_dir();
        let b = Heading::from_slot(2).to_world_dir();
        let nearer_a = a.lerp(b, 0.4);
        assert_eq!(Heading::from_world_dir(nearer_a), Some(Heading::from_slot(1)));
        assert_eq!(Heading::from_world_dir(Vec2::ZERO), None);
    }

    #[test]
    fn rotation_follows_the_compass() {
        let north: Quat = Heading::NORTH.into();
        assert!(north.abs_diff_eq(Quat::IDENTITY, 1e-6));
        let east: Quat = Heading::from_degrees(90.0).into();
        let forward = east * Vec3::NEG_Z;
        assert!(forward.abs_diff_eq(Vec3::X, 1e-5), "east faces +x, got {forward}");
    }
}
