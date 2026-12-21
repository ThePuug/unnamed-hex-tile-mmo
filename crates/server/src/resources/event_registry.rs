use bevy::prelude::*;
use world::events::Composite;
use world::Cover;

/// Server-side registry of world events: the composite every terrain
/// query goes through (INV-009), Arc-wrapped so async chunk generation
/// tasks share it.
#[derive(Resource, Clone)]
pub struct EventRegistry {
    composite: std::sync::Arc<Composite>,
}

impl EventRegistry {
    pub fn new(seed: u64) -> Self {
        Self { composite: std::sync::Arc::new(Composite::standard(seed)) }
    }

    /// The tiles of `coords` made ready together, as a chunk reads them.
    pub fn warm(&self, coords: &[(i32, i32)]) {
        self.composite.warm(coords);
    }

    /// The cells of the level `w` wide at `cells` made ready together: the
    /// summaries `w` wide, or the ground the parts of summaries three times
    /// as wide stand on.
    pub fn warm_level(&self, w: i64, cells: &[(i64, i64)]) {
        self.composite.warm_level(w, cells);
    }

    /// Get elevation at a hex tile position (discretized to z-level).
    pub fn elevation_at(&self, q: i32, r: i32) -> i32 {
        self.composite.elevation_at(q, r)
    }

    /// The ground at a tile: its level and the height it runs through.
    pub fn ground_at(&self, q: i32, r: i32) -> common::grid::Ground {
        self.composite.ground_at(q, r)
    }

    /// The water over a tile, its surface and the way it runs; None where
    /// the tile is dry.
    pub fn water_through_at(&self, q: i32, r: i32) -> Option<common::grid::Water> {
        self.composite.water_through_at(q, r)
    }

    /// The tiles under a column's ground, highest first.
    pub fn under_at(&self, q: i32, r: i32) -> Vec<(common::grid::Ground, i32)> {
        self.composite.under_at(q, r)
    }

    /// What stands in a tile's slots.
    pub fn cover_at(&self, q: i32, r: i32) -> Cover {
        self.composite.cover_at(q, r)
    }

    /// The den site this tile is, where it is one.
    pub fn den_at(&self, q: i32, r: i32) -> Option<common::den::Site> {
        self.composite.den_at(q, r)
    }

    /// Drain event metrics (reads gauges, resets interval counters).
    pub fn drain_metrics(&self) -> world::events::EventMetricsSnapshot {
        self.composite.drain_metrics()
    }
}

impl common::summary::SummarySource for EventRegistry {
    fn sample(&self, q: i32, r: i32) -> Option<common::summary::TileSample> {
        self.composite.sample(q, r)
    }

    fn cover(&self, w: i64, q: i32, r: i32) -> Option<Cover> {
        self.composite.cover(w, q, r)
    }

    fn cell(&self, r: u32, sq: i32, sr: i32) -> Option<(common::grid::Ground, u16)> {
        self.composite.cell(r, sq, sr)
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
        let world = Composite::standard(::world::WORLD_SEED);
        let haven = common_bevy::haven::HAVEN_LOCATION;
        let level = world.ground_at(haven.q, haven.r).z;
        assert!(level >= 1, "the haven stands at {level}, in the sea");
        for q in -4i32..=4 {
            for r in (-4).max(-q - 4)..=4.min(-q + 4) {
                let (q, r) = (haven.q + q, haven.r + r);
                assert!(world.tile_at(q, r).water.is_none(), "water at ({q}, {r})");
                assert!(common::grid::walked(world.ground_at(q, r).z, level, 1), "the ground at ({q}, {r}) is no walk from the haven's level");
                assert!(world.under_at(q, r).is_empty(), "the ground at ({q}, {r}) is hollow");
            }
        }
    }
}
