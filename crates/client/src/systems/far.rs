//! The world as the server has sent it: the server sends the clouds of
//! the islands round the player, and the client solves each island from
//! its cloud as the server does (INV-010). A cloud that comes changed is
//! another island, read again.

use std::sync::Arc;

use bevy::prelude::*;

/// The world as the server has sent it: the islands whose clouds have
/// come, under the seed it gave.
#[derive(Resource, Clone)]
pub struct Solved(pub Arc<world::World>);

impl Default for Solved {
    fn default() -> Self {
        Solved(Arc::new(world::World::given(0)))
    }
}

/// Takes the world's seed as the player enters, which lets go of the far
/// ground, and each cloud as it comes, which has the tiles that waited for
/// it built and its island read again where it changes one held. No other
/// island goes by it.
pub fn take(mut commands: Commands, mut reader: MessageReader<common_bevy::message::Do>, mut solved: ResMut<Solved>, mut reliefs: ResMut<crate::systems::relief::Reliefs>, map: Res<common_bevy::resources::map::Map>) {
    use common_bevy::message::{Do, Event};
    for message in reader.read() {
        match message {
            Do { event: Event::Init { seed, .. } } => {
                solved.0 = Arc::new(world::World::given(*seed));
                reliefs.clear(&mut commands);
            }
            Do { event: Event::Cloud { cloud, .. } } => {
                if solved.0.set(cloud.clone()) {
                    reliefs.reread(cloud.cell);
                }
            }
            _ => continue,
        }
        map.force_changed();
    }
}
