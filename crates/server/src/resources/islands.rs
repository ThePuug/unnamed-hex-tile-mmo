use bevy::prelude::*;
use world::{Cover, World};

/// The world the server reads its ground from, Arc-wrapped so the tasks
/// that build chunks share it.
#[derive(Resource, Clone)]
pub struct Islands {
    world: std::sync::Arc<World>,
}

impl Islands {
    /// The world under `seed`, its bouncers laid by `bounds`.
    pub fn new(seed: u64, bounds: common::throw::Bounds) -> Self {
        Self { world: std::sync::Arc::new(World::new(seed).bouncing(bounds)) }
    }

    /// The level a tile's ground stands at.
    pub fn elevation_at(&self, q: i32, r: i32) -> i32 {
        self.world.tile(q, r).ground.z
    }

    /// The ground at a tile: its level and the height it runs through.
    pub fn ground_at(&self, q: i32, r: i32) -> common::grid::Ground {
        self.world.tile(q, r).ground
    }

    /// The water over a tile; None where the tile is dry.
    pub fn water_through_at(&self, q: i32, r: i32) -> Option<common::grid::Water> {
        self.world.tile(q, r).water
    }

    /// The tiles under a column's ground, highest first, each with what stands
    /// in its slots.
    pub fn under_at(&self, q: i32, r: i32) -> Vec<(common::grid::Floor, Cover)> {
        self.world.tile(q, r).under
    }

    /// Where a tile's corners stand off its hexagon's.
    pub fn bends_at(&self, q: i32, r: i32) -> common::corner::Bends {
        self.world.bends(q, r)
    }

    /// What stands in a tile's slots.
    pub fn cover_at(&self, q: i32, r: i32) -> Cover {
        self.world.tile(q, r).cover
    }

    /// What the ground at a tile is to what might den there.
    pub fn habitat_at(&self, q: i32, r: i32) -> common::den::Habitat {
        self.world.habitat(q, r).unwrap_or(common::den::Habitat::Open)
    }

    /// The seed the world is under.
    pub fn seed(&self) -> u64 {
        self.world.seed()
    }

    /// The cloud of the island seated in `cell`, none in open sea.
    pub fn cloud(&self, cell: (i32, i32)) -> Option<world::island::Cloud> {
        self.world.cloud(cell)
    }

    /// The cell the tile at (q, r) lies in.
    pub fn cell_at(&self, q: i32, r: i32) -> (i32, i32) {
        self.world.cells_about(q, r, 0).first().copied().unwrap_or((i32::MIN, i32::MIN))
    }

    /// The cells within `rings` of the tile's own that seat an island.
    pub fn cells_about(&self, q: i32, r: i32, rings: u32) -> Vec<(i32, i32)> {
        self.world.cells_about(q, r, rings)
    }

    /// How many islands the world holds solved, and how many tiles read.
    pub fn held(&self) -> (usize, usize) {
        self.world.held()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The haven stands where its doc says: on land clear of the sea,
    /// level to within a step for some tiles about, with nothing hollow
    /// under it.
    #[test]
    fn the_haven_stands_on_broad_level_land() {
        let world = World::new(::world::WORLD_SEED);
        let haven = common_bevy::haven::HAVEN_LOCATION;
        let level = world.tile(haven.q, haven.r).ground.z;
        assert!(level >= 1, "the haven stands at {level}, in the sea");
        for q in -4i32..=4 {
            for r in (-4).max(-q - 4)..=4.min(-q + 4) {
                let tile = world.tile(haven.q + q, haven.r + r);
                assert!(tile.water.is_none(), "water at ({q}, {r}) from the haven");
                assert!(common::grid::walked(tile.ground.z, level), "the ground at ({q}, {r}) from the haven is no walk from its level");
                assert!(tile.under.is_empty(), "the ground at ({q}, {r}) from the haven is hollow");
            }
        }
    }

    /// Wood and stone are to be had a short walk from the haven, whatever its
    /// biome has little of.
    #[test]
    fn a_hub_can_be_begun_at_the_haven() {
        const NEAR: i32 = 60;
        let world = World::new(::world::WORLD_SEED);
        let haven = common_bevy::haven::HAVEN_LOCATION;
        let (mut trees, mut boulders) = (0, 0);
        for q in -NEAR..=NEAR {
            for r in (-NEAR).max(-q - NEAR)..=NEAR.min(-q + NEAR) {
                let cover = world.tile(haven.q + q, haven.r + r).cover;
                trees += cover.filled().filter(|(_, growth)| *growth != common::Content::Brush).count();
                boulders += cover.boulders().count();
            }
        }
        assert!(trees > 0 && boulders > 0, "{trees} trees and {boulders} boulders stand near the haven");
    }
}
