use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use std::time::Duration;
use crate::moment::Moment;

/// Health, as the server holds it and sends it
/// - state: what the actor has now
/// - max: Maximum HP calculated from ActorAttributes
#[derive(Clone, Component, Copy, Debug, Deserialize, Serialize)]
pub struct Health {
    pub state: f32,
    pub max: f32,
}

/// What a pool of `max` holding `state` holds once it is resized to
/// `new_max`: as full as it was, so a change of attributes neither fills
/// nor drains it.
fn resized(state: f32, max: f32, new_max: f32) -> f32 {
    if max > 0.0 { state / max * new_max } else { new_max }
}

impl Health {
    /// A pool of `max`, full
    pub fn full(max: f32) -> Self {
        Self { state: max, max }
    }

    /// Resizes the pool to `max`, as full as it was
    pub fn resize(&mut self, max: f32) {
        *self = Self { state: resized(self.state, self.max, max), max };
    }

    /// What the actor has now
    pub fn current(&self) -> f32 {
        self.state
    }
}

/// Endurance, as the server holds it and sends it: what an actor spends on
/// every skill, as it starts. A skill that costs more than its user holds
/// is refused. It refills steadily, in combat or out
/// (`resources::regenerate_resources`).
#[derive(Clone, Component, Copy, Debug, Deserialize, Serialize)]
pub struct Endurance {
    pub state: f32,
    pub max: f32,
}

impl Endurance {
    /// A pool of `max`, full
    pub fn full(max: f32) -> Self {
        Self { state: max, max }
    }

    /// Resizes the pool to `max`, as full as it was
    pub fn resize(&mut self, max: f32) {
        *self = Self { state: resized(self.state, self.max, max), max };
    }
}

/// Guard: what a creature has to be brought through before it stands open.
/// A parry and the blows that strike it drain it (`Tuning::blow`,
/// `Tuning::parry_guard`), and one left alone gathers it again. At none it is
/// open, held where it stands and struck harder, until its guard is whole
/// again. A player has none. The server sends it as it is drained and both
/// sides gather it (`resources::gather_guard`).
#[derive(Clone, Component, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Guard {
    pub state: f32,
    pub max: f32,
    /// Seconds until it gathers, or, broken, until it is whole
    pub rest: f32,
}

impl Guard {
    /// A guard of `max`, whole
    pub fn full(max: f32) -> Self {
        Self { state: max, max, rest: 0.0 }
    }

    /// Takes `points` of it. Whether that broke it, when it stays open for
    /// `open` seconds; else it rests for `rest`. A broken one has none to
    /// take.
    pub fn drain(&mut self, points: f32, rest: f32, open: f32) -> bool {
        if self.broken() || points <= 0.0 {
            return false;
        }
        self.state = (self.state - points).max(0.0);
        self.rest = if self.broken() { open } else { rest };
        self.broken()
    }

    /// Runs it on `dt` seconds, gathering `regen` of its whole a second once
    /// it has rested
    pub fn gather(&mut self, regen: f32, dt: f32) {
        if self.rest > 0.0 {
            self.rest -= dt;
            if self.rest <= 0.0 && self.broken() {
                self.state = self.max;
            }
        } else {
            self.state = (self.state + regen * self.max * dt).min(self.max);
        }
    }

    /// Whether its holder stands open
    pub fn broken(&self) -> bool {
        self.state <= 0.0
    }
}

/// Combat state component tracking whether entity is in combat
/// - in_combat: Whether entity is currently in combat, which it is from the
///   moment a foe takes it as its target, or a blow is given or taken
/// - last_action: the moment of the last combat action, on the server's clock
#[derive(Clone, Component, Copy, Debug, Deserialize, Serialize)]
pub struct CombatState {
    pub in_combat: bool,
    #[serde(skip)]
    pub last_action: Moment,
}

impl Default for CombatState {
    fn default() -> Self {
        Self {
            in_combat: false,
            last_action: Moment::ZERO,
        }
    }
}

/// The location players enter and respawn at, standing on the haven's
/// ground. The server inserts it once that ground is read, which takes a
/// while after start; until then it is absent.
#[derive(Clone, Copy, Debug, Resource)]
pub struct SpawnPoint(pub qrz::Qrz);

/// Respawn timer for dead players
#[derive(Clone, Component, Copy, Debug)]
pub struct RespawnTimer {
    /// The moment of death, on the server's clock
    pub death_time: Moment,
}

impl RespawnTimer {
    pub fn new(death_time: Moment) -> Self {
        Self { death_time }
    }

    /// Whether a player that waits `wait` before it stands again does by
    /// `now`
    pub fn should_respawn(&self, now: Moment, wait: Duration) -> bool {
        now.since(self.death_time) >= wait
    }
}
