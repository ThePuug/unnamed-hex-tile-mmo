//! The keys that drive movement, a bit to each, sent with every input message:
//! the held keys the server integrates over the client-timed input. The
//! heading is what the turn keys have produced, on both sides alike, but of a
//! player locked on a foe: which way that foe stands is its client's to say,
//! as the aim of a mouse would be, and goes with the keys.

use bevy::prelude::*;
use super::heading::{Course, Heading};
use serde::{Deserialize, Serialize};

/// Travel along the heading at the entity's speed.
pub const KB_FORWARD: u16 = 1 << 0;
/// Travel opposite the heading; the heading, and so the facing, holds.
pub const KB_BACK: u16 = 1 << 1;
/// Turn the heading counter-clockwise, one bearing per repeat interval.
pub const KB_LEFT: u16 = 1 << 2;
/// Turn the heading clockwise, one bearing per repeat interval.
pub const KB_RIGHT: u16 = 1 << 3;
/// A press of the jump key, which acts once, as the input carrying it
/// opens (`movement::press`): a jump from the ground, a glider opened or
/// let go in the air. Set for the one input the press opens, so a held
/// key presses once.
pub const KB_JUMP: u16 = 1 << 4;
/// Travel to the left of the heading; the heading, and so the facing, holds.
pub const KB_SIDE_LEFT: u16 = 1 << 5;
/// Travel to the right of the heading.
pub const KB_SIDE_RIGHT: u16 = 1 << 6;
/// A press of the dash key, which acts once as the jump's does
/// (`movement::dash`): a dash the way the input's other keys travel.
pub const KB_DASH: u16 = 1 << 7;
/// Its player has a blow or a skill under way, through which it goes at what
/// pace its build keeps (`movement::MovementInput::keeps`). Its client says so
/// with the keys, as both sides then go slower at one moment of its input.
pub const KB_EASE: u16 = 1 << 8;
/// Its player's sprint ends: it parries, but for a build that sprints through
/// its own doings, or a blow has landed on it.
pub const KB_HALT: u16 = 1 << 9;

#[derive(Clone, Component, Copy, Default, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct KeyBits {
    pub key_bits: u16,
    /// The heading it holds to whatever the turn keys do, of one locked on a
    /// foe.
    pub faces: Option<Heading>,
    #[serde(skip)] pub accumulator: u128,
}

impl From<u16> for KeyBits {
    /// These keys held, and no foe faced
    fn from(key_bits: u16) -> Self {
        Self { key_bits, ..default() }
    }
}

impl KeyBits {
    pub fn is_pressed(&self, key: u16) -> bool {
        self.key_bits & key != 0
    }

    pub fn set_pressed<T>(&mut self, keys: T, pressed: bool)
    where T : IntoIterator<Item = u16>, {
        for k in keys.into_iter() {
            if pressed { self.key_bits |= k; }
            else { self.key_bits &= !k; }
        }
    }

    /// Which way against its heading the entity travels, None for one that
    /// does not: two keys that oppose each other cancel.
    pub fn course(&self) -> Option<Course> {
        let axis = |on: u16, against: u16| self.is_pressed(on) as i8 - self.is_pressed(against) as i8;
        Course::of(axis(KB_FORWARD, KB_BACK), axis(KB_SIDE_RIGHT, KB_SIDE_LEFT))
    }

    /// Bearings the heading turns per repeat: -1 counter-clockwise for
    /// left, 1 clockwise for right, 0 for neither or both, or facing a foe.
    pub fn turn(&self) -> i8 {
        if self.faces.is_some() { 0 } else { self.is_pressed(KB_RIGHT) as i8 - self.is_pressed(KB_LEFT) as i8 }
    }

    /// The heading an entity at `heading` has under this input from the moment
    /// it runs: the one it faces, at once, unless it is held where it cannot
    /// turn at all, its `turn_pace` none. Asked before each piece of the input
    /// is run, on both sides, as each piece may find it freed.
    pub fn faced(&self, heading: Heading, turn_pace: f32) -> Heading {
        self.faces.filter(|_| turn_pace > 0.0).unwrap_or(heading)
    }

    /// The share of its pace it goes at under this input
    /// (`movement::MovementInput::keeps`), for a build that keeps `kept` of it
    /// through its own blows (`ActorAttributes::pace_kept`).
    pub fn keeps(&self, kept: f32) -> f32 {
        if self.is_pressed(KB_EASE) { kept } else { 1.0 }
    }

    /// Whether this input ends its sprint (`movement::MovementInput::halts`),
    /// for that build.
    pub fn halts(&self, kept: f32) -> bool {
        self.is_pressed(KB_HALT) || self.keeps(kept) <= 0.0
    }

    /// Whether two inputs would drive the same movement.
    pub fn same_input(&self, other: &KeyBits) -> bool {
        self.key_bits == other.key_bits && self.faces == other.faces
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_set_and_clear() {
        let mut input = KeyBits::default();
        input.set_pressed([KB_FORWARD, KB_JUMP], true);
        assert!(input.is_pressed(KB_FORWARD) && input.is_pressed(KB_JUMP));
        input.set_pressed([KB_JUMP], false);
        assert!(input.is_pressed(KB_FORWARD) && !input.is_pressed(KB_JUMP));
    }

    #[test]
    fn same_input_ignores_the_accumulator() {
        let a = KeyBits { accumulator: 5, ..KB_FORWARD.into() };
        let b = KeyBits { accumulator: 9, ..a };
        assert!(a.same_input(&b));
        assert!(!a.same_input(&KeyBits { faces: Some(Heading::NORTH), ..a }));
        assert!(!a.same_input(&KeyBits { key_bits: KB_FORWARD | KB_LEFT, ..a }));
        assert!(!a.same_input(&KeyBits { key_bits: 0, ..a }));
    }

    #[test]
    fn opposed_keys_cancel() {
        let both = KeyBits::from(KB_FORWARD | KB_BACK | KB_LEFT | KB_RIGHT);
        assert!(both.course().is_none() && both.turn() == 0);
        let back_left = KeyBits::from(KB_BACK | KB_LEFT);
        assert!(back_left.course() == Some(Course::BACK) && back_left.turn() == -1);
        let right = KeyBits::from(KB_RIGHT);
        assert!(right.course().is_none() && right.turn() == 1);
        let across = KeyBits::from(KB_SIDE_LEFT | KB_SIDE_RIGHT | KB_FORWARD);
        assert_eq!(across.course(), Some(Course::AHEAD));
    }

    #[test]
    fn one_facing_a_foe_has_that_heading_whatever_the_turn_keys_do_unless_it_is_rooted() {
        let foe = Heading::NORTH.turned(11);
        let locked = KeyBits { faces: Some(foe), ..KB_LEFT.into() };
        assert_eq!((locked.turn(), locked.faced(Heading::NORTH, 0.3)), (0, foe));
        assert_eq!(locked.faced(Heading::NORTH, 0.0), Heading::NORTH);
        assert_eq!(KeyBits::from(KB_LEFT).faced(foe, 1.0), foe, "facing no one it keeps its own");
    }
}
