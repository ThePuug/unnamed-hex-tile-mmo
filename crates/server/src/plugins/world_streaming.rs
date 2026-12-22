use bevy::prelude::*;

use common_bevy::chunk::WorldDiscoveryCache;
use crate::systems::{actor, clouds, warming, world};

/// Plugin for server-side terrain streaming.

/// Owns chunk discovery, async generation and polling.
pub struct WorldStreamingPlugin;

impl Plugin for WorldStreamingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<WorldDiscoveryCache>();
        app.init_resource::<actor::ChunkTaskQueue>();
        app.init_resource::<warming::Warming>();

        app.init_resource::<world::Anchor>();
        app.add_systems(Startup, world::setup);

        app.add_systems(Update, (
            actor::do_spawn_discover,
            actor::try_discover_chunk,
            actor::poll_chunk_tasks,
            clouds::send,
            warming::warm_ahead,
        ));
    }
}
