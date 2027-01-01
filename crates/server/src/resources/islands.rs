use bevy::prelude::*;
use world::{Cover, World};

/// The world the server reads its ground from, Arc-wrapped so the tasks
/// that build chunks share it.
#[derive(Resource, Clone)]
pub struct Islands {
    world: std::sync::Arc<World>,
}

impl Islands {
    /// The world under `seed`, its bouncers laid by `bounds` and its islands drawn by
    /// `shaping`.
    pub fn new(seed: u64, bounds: common::throw::Bounds, shaping: common::shaping::Shaping) -> Self {
        Self { world: std::sync::Arc::new(World::new(seed).bouncing(bounds).shaped(shaping)) }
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

    /// What the world made of `tile` that a map of the ground is told: whether one
    /// of its own ways runs over it, and whether it is hollowed out of the rock.
    pub fn made(&self, tile: qrz::Qrz) -> common_bevy::chart::Made {
        let column = self.world.tile(tile.q, tile.r);
        let open = tile.z == column.ground.z;
        common_bevy::chart::Made { road: if open { column.road } else { column.ways_under.contains(&tile.z) }, bored: !open && column.bored.contains(&tile.z) }
    }

    /// The biome of the island seated in `cell`, none in open sea.
    pub fn biome(&self, cell: (i32, i32)) -> Option<common::Biome> {
        self.world.biome(cell)
    }

    /// The tile of a bridge's deck that may lie over a column, laid or not.
    pub fn deck_at(&self, q: i32, r: i32) -> Option<world::bridge::Deck> {
        self.world.deck(q, r)
    }

    /// Where a bridge may stand on the continent about a tile, and between two islands.
    pub fn crossings(&self, q: i32, r: i32) -> Vec<world::bridge::Crossing> {
        self.world.crossings(q, r)
    }

    pub fn crossing(&self, of: [world::CellId; 2]) -> Option<world::bridge::Crossing> {
        self.world.crossing(of)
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
        self.world.cell_at(q, r)
    }

    /// The cell whose island the tile at (q, r) is the ground of, none out at sea.
    pub fn cell_of(&self, q: i32, r: i32) -> Option<(i32, i32)> {
        self.world.cell_of(q, r)
    }

    /// The region of cells whose islands are one continent with the one in
    /// `cell`.
    pub fn continent_of(&self, cell: (i32, i32)) -> (i32, i32) {
        world::continent::region(cell)
    }

    /// The cells of the islands whose middles lie within `rings` cells of a tile, and half of one more.
    pub fn cells_about(&self, q: i32, r: i32, rings: u32) -> Vec<(i32, i32)> {
        self.world.cells_about(q, r, rings)
    }

    /// How many islands the world holds solved, and how many tiles read.
    pub fn held(&self) -> (usize, usize) {
        self.world.held()
    }
}
