use bevy::prelude::*;
use qrz::Qrz;

use crate::components::{heading::{Course, Heading}, position::Position, Air};

/// What the last movement intent told other clients, and the position at the
/// previous tick so motion since then can be detected. Server only.
#[derive(Component, Debug, Default)]
pub struct MovementIntentState {
    pub last_tick: Position,
    pub sent_heading: Heading,
    /// The way its own keys have it go, a player's: a body that slides along
    /// a wall goes another. One that clings goes as it is steered, for up a
    /// face it covers no ground. Any other NPC's is read off its motion
    pub course: Option<Course>,
    pub sent_course: Option<Course>,
    pub sent_tile: Qrz,
    /// Compared by kind: a fall's age moves every tick.
    pub sent_air: Air,
    pub sent_burdened: bool,
    pub sent_sprints: bool,
}
