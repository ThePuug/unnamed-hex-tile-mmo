pub mod map;

use std::collections::{HashMap, VecDeque};

use bevy::prelude::*;

use crate::{components::{position::Position, status::Status}, message::Event, systems::bodies::Shut};

#[derive(Clone, Default, Resource)]
pub struct InputQueues {
    queues: HashMap<Entity, InputQueue>,
}

impl InputQueues {
    pub fn get(&self, ent: &Entity) -> Option<&InputQueue> {
        self.queues.get(ent)
    }

    pub fn get_mut(&mut self, ent: &Entity) -> Option<&mut InputQueue> {
        self.queues.get_mut(ent)
    }

    pub fn insert(&mut self, ent: Entity, queue: InputQueue) {
        // INV-002: every input queue holds at least one input, from the
        // moment it is inserted
        assert!(
            !queue.queue.is_empty(),
            "Queue invariant violation: attempted to insert empty queue for entity {ent}"
        );
        self.queues.insert(ent, queue);
    }

    pub fn extend_one(&mut self, (ent, queue): (Entity, InputQueue)) {
        self.insert(ent, queue);
    }

    pub fn remove(&mut self, ent: &Entity) -> Option<InputQueue> {
        self.queues.remove(ent)
    }

    pub fn iter_mut(&mut self) -> impl Iterator<Item = (Entity, &mut InputQueue)> {
        self.queues.iter_mut().map(|(&k, v)| (k, v))
    }

    pub fn iter(&self) -> impl Iterator<Item = (Entity, &InputQueue)> {
        self.queues.iter().map(|(&k, v)| (k, v))
    }

    /// Returns iterator over all entities with queues
    /// Note: All queues always have at least 1 input (the accumulating one)
    pub fn entities(&self) -> impl Iterator<Item = &Entity> {
        self.queues.keys()
    }
}

/// An input held in a queue, and what it runs under.
#[derive(Clone, Debug)]
pub struct Queued {
    /// The `Event::Input`: the server's with all the time it has run, the
    /// client's with what has not gone on the wire yet.
    pub input: Event,
    /// The time of it that has, a piece to each message, in order: the
    /// client's, which replays the pieces the server runs.
    pub sent: Vec<Piece>,
    /// The tiles shut to its player as the piece not yet sent began, the
    /// client's
    pub shut: Shut,
    /// The status it opened under where that changed as it opened, and none
    /// where it runs on what the one before it left: the client's, which
    /// replays each on what its player moved under then.
    pub under: Option<Status>,
    /// Whether its player was in a fight as it opened, the client's, which a
    /// press asks ([`crate::systems::movement::press`])
    pub fights: bool,
}

/// A piece of an input's time, and the tiles shut to its player as it began:
/// a foe that comes to stand where the player has since walked never stops
/// the walk there again as it is replayed.
#[derive(Clone, Copy, Debug)]
pub struct Piece {
    pub dt: u16,
    pub shut: Shut,
}

impl Queued {
    /// `input`, run on what the one before it leaves.
    pub fn next(input: Event) -> Self {
        Queued { input, sent: Vec::new(), shut: Shut::NONE, under: None, fights: false }
    }
}

#[derive(Clone, Debug, Default, Resource)]
pub struct InputQueue {
    /// The newest at the front, the one still open.
    pub queue: VecDeque<Queued>,
    /// Microseconds of fixed time not yet attributed to an input, so a
    /// 15.625 ms tick alternates 15 and 16 ms instead of losing the fraction.
    pub residual_us: u32,
    /// Where every input of it played left its player, as of the last tick:
    /// the client's
    pub at: Option<Position>,
    /// Whether they left it at a sprint, or in the dash that runs on into one
    pub sprints: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[should_panic(expected = "Queue invariant violation: attempted to insert empty queue")]
    fn test_insert_empty_queue_panics() {
        let mut buffers = InputQueues::default();
        let entity = Entity::from_raw_u32(1).unwrap();
        let empty_queue = InputQueue::default(); // Empty queue

        // This should panic due to invariant violation
        buffers.insert(entity, empty_queue);
    }
}
