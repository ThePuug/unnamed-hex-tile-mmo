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

    /// The surface water stands at over a tile as a z-level, or None where
    /// the tile is dry.
    pub fn ground_at(&self, q: i32, r: i32) -> common::grid::Ground {
        self.composite.ground_at(q, r)
    }

    pub fn water_at(&self, q: i32, r: i32) -> Option<i32> {
        self.composite.water_at(q, r)
    }

    /// The water over a tile, its surface and the way it runs; None where
    /// the tile is dry.
    pub fn water_through_at(&self, q: i32, r: i32) -> Option<common::grid::Water> {
        self.composite.water_through_at(q, r)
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
