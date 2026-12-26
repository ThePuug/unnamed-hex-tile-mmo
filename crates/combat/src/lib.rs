//! # Combat
//!
//! The fight as the live server runs it, with no networking: every
//! ability through one gate, activations and recharges, blocks and
//! interrupts, damage, targeting, how NPCs behave, and the
//! engagements they fight in. The server installs it with its network
//! round it; the balance arena (`crates/arena`) installs it bare, so the
//! arena fights by the rules players meet.

pub mod abilities;
pub mod actor;
pub mod behaviour;
pub mod dice;
pub mod engagement;
pub mod landing;
pub mod leap;
mod plugin;
pub mod runes;
pub mod state;
pub mod targeting;

pub use plugin::{BehaviourPlugin, CombatPlugin};

use bevy::prelude::*;
use common_bevy::moment::Moment;

/// The game's clock: what the server's `Time` has run, in milliseconds,
/// from `elapsed_offset` (0 live; a test starts it where it likes). An
/// activation's and a recharge's moments and a client's `Init` and `Pong`
/// are all stamped on it, each a [`Moment`]. The world's calendar is not:
/// it is read off this clock through `calendar`, which an admin may shift
/// or hold, sent to every client and read by the date, the sky and the
/// weather alone. A moment of the calendar is billions of milliseconds; as
/// a float it keeps minutes, so it never reaches timing.
#[derive(Default, Resource)]
pub struct RunTime {
    pub elapsed_offset: u128,
    pub calendar: common_bevy::systems::Calendar,
}

impl RunTime {
    /// The game's clock at `time`
    pub fn now(&self, time: &Time) -> Moment {
        Moment::from_millis(time.elapsed().as_millis() as u64 + self.elapsed_offset as u64)
    }

    /// The calendar's moment at `time`: what a time kept past the server
    /// is measured on.
    pub fn when(&self, time: &Time) -> common_bevy::systems::When {
        self.calendar.when(self.now(time))
    }
}

/// `ent` stepped of its own (`abilities::stepped`): the skill it was
/// activating, if any, is cancelled once it has settled, unless its build
/// moves through its activations; the skill it had queued is let go and
/// its chain of queued skills ends. Whatever walks a player by its input
/// triggers it, and a turn never does. The server's own; it never crosses
/// the wire.
#[derive(Event, Debug, Clone, Copy)]
pub struct Stepped {
    pub ent: Entity,
}

/// `ent` dashed: the skill it had under way is broken off. The server's own,
/// as [`Stepped`] is.
#[derive(Event, Debug, Clone, Copy)]
pub struct Dashed {
    pub ent: Entity,
}
