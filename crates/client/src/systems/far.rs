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

/// Takes the world's seed as the player enters and each cloud as it
/// comes. A cloud that changes an island held lets go of the far ground,
/// which is read again, and has the tiles that waited for it built.
pub fn take(mut commands: Commands, mut reader: MessageReader<common_bevy::message::Do>, mut solved: ResMut<Solved>, mut reliefs: ResMut<crate::systems::relief::Reliefs>, map: Res<common_bevy::resources::map::Map>) {
    use common_bevy::message::{Do, Event};
    for message in reader.read() {
        let changed = match message {
            Do { event: Event::Init { seed, .. } } => {
                solved.0 = Arc::new(world::World::given(*seed));
                true
            }
            Do { event: Event::Cloud { cloud, .. } } => solved.0.set(cloud.clone()),
            _ => continue,
        };
        if changed {
            reliefs.clear(&mut commands);
            map.force_changed();
        }
    }
}
