//! A landmass's rivers as a cell of any level reads them: the few beds
//! that matter to it, found from the rivers themselves as it is carved.
//!
//! A valley's walls run far, so a river is read from hundreds of tiles
//! off, and nearly every river that far away stands above the ground a
//! cell has. So the beds in reach are sampled and those that can stand
//! below the ground kept, a short list, and the cell is carved from that.
//! Nothing of the sampling is kept: a river is its edges, held once by
//! the landmass, and sampling the few in reach costs less than keeping
//! every sample of every river for every stretch of ground that read it.
//!
//! The tiles of a patch have almost the same list, so below the grain it
//! is found once for the patch, as high as its highest ground asked for,
//! and each tile checks it; a count of patches is remembered and no more.
//! A cell as wide as the grain or wider is read once, and its list is
//! let go with it. A cell is carved the same whichever way its list is
//! found: it holds every bed that can stand below it.

use std::sync::Arc;

use dashmap::DashMap;

use super::bake::{Rivers, GRAIN};
use super::cut::{self, Band, Sample};
use super::geom::cube_round;
use crate::SQRT_3;

/// How far past a patch a bed whose water may stand over a point of it
/// lies, in tiles: a trunk's half width and the wall its water climbs.
const OVER: f64 = 160.0;

/// How far above the ground that first asked a patch's list is made for,
/// in levels: ground a little higher in the patch finds its beds there.
const SLACK: f64 = 64.0;

/// How many patches a reach remembers before it forgets them all.
const PATCHES: usize = 2048;

/// A cell as its rivers carve it: how far they cut its ground at its
/// centre, the surface of a river's water over it with how far that river
/// falls a tile and the way it runs on, and which of its nine children
/// stand under a river's water.
pub struct Carved {
    pub cut: f64,
    pub water: Option<(f64, f64, (f64, f64))>,
    pub parts: u16,
}

/// The beds that can matter to a patch's points: those that can stand
/// below ground as high as `high`, and those whose water can stand over
/// one.
struct Patch {
    high: f64,
    low: Vec<Sample>,
    over: Vec<Sample>,
}

/// One landmass's rivers as the ground reads them.
pub struct Reach {
    rivers: Arc<Rivers>,
    patches: DashMap<(i64, i64, i64), Arc<Patch>>,
}

impl Reach {
    pub fn new(rivers: Arc<Rivers>) -> Self {
        Reach { rivers, patches: DashMap::new() }
    }

    pub fn rivers(&self) -> &Rivers {
        &self.rivers
    }

    /// The beds that can matter within `radius` tiles of the tile
    /// `middle`, as the level `read` wide samples them: those that can
    /// stand below `high` there, and those at least `least` in half width
    /// whose water can stand over a point of it.
    fn patch(&self, read: i64, middle: (i64, i64), radius: f64, high: f64, least: f64) -> Patch {
        let p = self.rivers.params();
        let far = p.ring * GRAIN as f64;
        let mut band = Band::empty(GRAIN, far, read);
        // Every edge within reach of the patch, and an edge's own length.
        band.add(self.rivers.near(middle, radius + far + 2.0 * GRAIN as f64), &p);
        let (mq, mr) = (middle.0 as f64, middle.1 as f64);
        let mut found = Vec::new();
        band.below(mq, mr, far + radius, radius, high, &mut found);
        let low = found.iter().map(|(_, s)| *s).collect();
        band.below(mq, mr, radius + OVER, radius, f64::INFINITY, &mut found);
        Patch { high, low, over: found.iter().map(|(_, s)| *s).filter(|s| s.bed() >= least).collect() }
    }

    /// The cell (i, j) of the level `w` wide, its centre's ground at
    /// `ground`, carved by the rivers in reach.
    pub fn carve(&self, w: i64, i: i64, j: i64, ground: f64) -> Carved {
        let (q, r) = (i * w, j * w);
        // Water stands on a cell where a bed is as wide as it, and on a
        // coarser cell's child where one is as wide as the child.
        let least = (w / 3).max(1) as f64 / SQRT_3;
        let carving = if w >= GRAIN {
            // Sampled no closer than the rivers were routed.
            let patch = self.patch(GRAIN, (q, r), w as f64, ground, least);
            cut::carve(&patch.low, &patch.over, w, i, j, ground)
        } else {
            let (gi, gj) = cube_round(q as f64 / GRAIN as f64, r as f64 / GRAIN as f64);
            let key = (w, gi, gj);
            let held = self.patches.get(&key).map(|patch| patch.clone()).filter(|patch| patch.high >= ground);
            let patch = held.unwrap_or_else(|| {
                let patch = Arc::new(self.patch(w, (gi * GRAIN, gj * GRAIN), GRAIN as f64 / SQRT_3 + 2.0 * w as f64, ground + SLACK, least));
                if self.patches.len() >= PATCHES {
                    self.patches.clear();
                }
                self.patches.insert(key, patch.clone());
                patch
            });
            cut::carve(&patch.low, &patch.over, w, i, j, ground)
        };
        Carved { cut: carving.cut, water: carving.wet, parts: carving.parts }
    }
}
