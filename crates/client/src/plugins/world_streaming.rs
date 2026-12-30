use bevy::prelude::*;

use crate::{
    plugins::shell::Stays,
    resources::{LoadedChunks, LodTriangleStats, SummaryMeshes, TerrainMaterial},
    systems::world,
};

/// Terrain streaming and LoD mesh generation: chunk loading, eviction, and
/// the summary mesh pipeline (dispatch → async build → poll → spawn/update
/// entities).
pub struct WorldStreamingPlugin;

impl Plugin for WorldStreamingPlugin {
    fn build(&self, app: &mut App) {
        app.of_the_world(LoadedChunks::default);
        app.of_the_world(SummaryMeshes::default);
        app.init_resource::<LodTriangleStats>();
        app.init_resource::<crate::systems::far::Solved>();
        app.of_the_world(crate::systems::relief::Reliefs::default);
        app.init_resource::<TerrainMaterial>();
        app.of_the_world(crate::resources::EdgeCenters::default);
        app.init_resource::<crate::resources::CardBand>();
        app.of_the_world(crate::systems::places::Places::default);
        app.of_the_world(crate::systems::bridges::Bridges::default);

        app.add_systems(Update, (
            crate::systems::gathering::apply,
            crate::systems::places::apply.after(crate::systems::far::take),
            crate::systems::far::take,
            crate::systems::relief::draw.after(crate::systems::places::apply).run_if(resource_exists::<crate::plugins::cover::CoverKit>),
            world::dispatch_summary_tasks,
            world::poll_summary_meshes.after(world::dispatch_summary_tasks),
            world::update_terrain_cut,
        ));
    }
}
