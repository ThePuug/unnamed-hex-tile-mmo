//! The carving: the ground cut by the rivers that run on it, at every
//! level a read may stand on.
//!
//! The rivers are the layer beneath's, a landmass's routed once and
//! published ([`super::water`]). This layer's cell is as wide as a river
//! is read from, so a cell and its ring hold every river that can reach a
//! tile of it: the cell prepares the beds in its reach once, and each tile
//! is the ground beneath it cut by their valleys ([`crate::water::carve`]).
//!
//! A read on the level `w` wide ([`TileView::w`]) stands at that level's
//! cell centred on the tile: its height, the water standing over it and
//! the slope of the level's ground; a tile's read is the tile's. Cell
//! (i, j) of a level is centred on tile `(i, j)·w`, so the world's origin
//! is a centre at every level, as a summary's is
//! (`common::summary::center_tile`), and a summary of a level is that
//! level's cell. Every level reads the same rivers, so a river lies where
//! it lies at each, and every layer above stands on the ground the game
//! draws at the level it is read at.

use std::any::Any;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use dashmap::DashMap;

use super::water::{SiteIndex, SiteWater};
use super::{Below, CellScope, TileOutput, TileView, WorldEvent, RING_CLEARANCE};
use crate::continents;
use crate::hex_to_world;
use crate::lattice::DIRECTIONS;
use crate::water::bake::GRAIN;
use crate::water::carve::Reach;
use crate::water::geom::CHILD_OFFSETS;
use crate::water::terrain::Cell;
use crate::water::RING;

/// The widest level a read stands on, in tiles: the far view's coarsest.
pub const WIDEST: i64 = 243;

/// How far from a tile of a cell the layer reads rivers, in tiles: the
/// widest level's cell beside the tile's own, which the slope of that
/// level's ground is read through, then as far as a valley's walls run
/// from its river, and a river edge's own length.
pub const CARVE_REACH: f64 = WIDEST as f64 + RING * GRAIN as f64 + 2.0 * GRAIN as f64;

/// The cell scale: one ring holds everything within [`CARVE_REACH`].
pub const CARVE_CELL: u32 = (CARVE_REACH / RING_CLEARANCE) as u32 + 1;

/// How many carved cells a cell of the layer remembers before it forgets
/// them all: a read takes a cell and the six round it, so each is asked
/// for seven times over.
const REMEMBERED: usize = 50_000;

/// The carving as a layer of the stack.
pub struct CarveEvent {
    /// Land tiles read that no site's water holds.
    landless: AtomicU64,
}

impl CarveEvent {
    pub fn new() -> Self {
        CarveEvent { landless: AtomicU64::new(0) }
    }

    /// A land tile no site's water holds, counted and logged: a seam, an
    /// error. The log thins to the counts that are powers of two.
    fn landless(&self, q: i32, r: i32) {
        let n = self.landless.fetch_add(1, Ordering::Relaxed) + 1;
        if n.is_power_of_two() {
            tracing::error!("land tile ({q}, {r}) lies in no site's water: {n} such tiles read");
        }
    }
}

impl Default for CarveEvent {
    fn default() -> Self {
        Self::new()
    }
}

/// What a cell's tiles are carved by: the ground beneath, and each site
/// in reach with its rivers as the cell reads them. A site's rivers are
/// routed the first time a tile of its land is carved here, never for
/// standing in reach alone: a continent across the sea is routed when its
/// ground is read.
struct Carving {
    seed: u64,
    below: Below,
    sites: Vec<(Arc<SiteWater>, OnceLock<Reach>)>,
    cells: DashMap<(i64, i64, i64), Option<Cell>>,
}

impl Carving {
    /// The cell (i, j) of the level `w` wide, its tile `known` where the
    /// read has it already; none over open sea or past a site's water.
    fn cell(&self, w: i64, i: i64, j: i64, known: Option<&TileView>) -> Option<Cell> {
        if let Some(hit) = self.cells.get(&(w, i, j)) {
            return hit.clone();
        }
        let (q, r) = (i * w, j * w);
        let (wx, wy) = hex_to_world(q as i32, r as i32);
        let cell = continents::land_site(wx, wy, self.seed).and_then(|id| {
            let (site, reach) = self
                .sites
                .iter()
                .find(|(site, _)| site.site() == id)
                .unwrap_or_else(|| panic!("site {id:?} holds tile ({q}, {r}) and is in reach of no cell reading it: the rivers' cell is too small"));
            let reach = reach.get_or_init(|| Reach::new(site.rivers().clone()));
            let rivers = reach.rivers();
            if !rivers.holds(q, r) {
                return None;
            }
            let fetched;
            let view = match known {
                Some(view) => view,
                None => {
                    fetched = self.below.tile(q as i32, r as i32);
                    &fetched
                }
            };
            if w > WIDEST {
                return None;
            }
            let carved = reach.carve(w, i, j, view.elevation);
            let fine = view.elevation + carved.cut;
            let z = (fine + 0.5).floor();
            // A river's water, a lake's where it stands higher, and the
            // sea's over the ocean's ground below it.
            let lake = rivers.lake(q, r).map(|level| (level + 0.5).floor()).filter(|&level| level > z);
            let river = carved.water.map(|water| water.0);
            let water = match (river, lake) {
                (Some(a), Some(b)) => Some(a.max(b)),
                (a, b) => a.or(b),
            };
            // The river's, where its water is what stands over the cell.
            let flowing = carved.water.filter(|river| lake.is_none_or(|level| river.0 >= level));
            let (fall, run) = flowing.map_or((0.0, (0.0, 0.0)), |river| (river.1, river.2));
            // Past every plate's outline lies open ocean.
            let ocean = view.crust.is_none_or(|crust| !crust.continental);
            // A child is wet under a lake as the cell is: where the lake
            // stands above the sea and over the ground at its centre,
            // which is read only where a lake lies round it.
            let d = w / 3;
            let lakes = if d == 0 {
                0
            } else {
                CHILD_OFFSETS.iter().enumerate().fold(0, |wet, (k, &(oi, oj))| {
                    let (cq, cr) = (q + oi * d, r + oj * d);
                    let Some(level) = rivers.lake(cq, cr).map(|level| (level + 0.5).floor()).filter(|&level| level > 0.0) else { return wet };
                    let ground = self.below.tile(cq as i32, cr as i32).elevation;
                    let floor = (ground + reach.carve(d, i * 3 + oi, j * 3 + oj, ground).cut + 0.5).floor();
                    if level > floor { wet | 1 << k } else { wet }
                })
            };
            Some(Cell { z, zd: (view.elevation + 0.5).floor(), fine, cut: carved.cut, water: water.or((ocean && z < 0.0).then_some(0.0)), fall, run, wet_parts: carved.parts | lakes })
        });
        if self.cells.len() >= REMEMBERED {
            self.cells.clear();
        }
        self.cells.insert((w, i, j), cell.clone());
        cell
    }

    /// The cell of the level `w` wide centred on the tile `below` is, and
    /// how steeply that level's ground climbs there, in z-levels per
    /// world unit along x and y: the plane through its six neighbouring
    /// cells' heights, a neighbour no site's water holds read as level
    /// with it.
    fn ground(&self, below: &TileView) -> Option<(Cell, (f64, f64))> {
        let w = below.w;
        let (i, j) = (below.q as i64 / w, below.r as i64 / w);
        debug_assert!(i * w == below.q as i64 && j * w == below.r as i64, "({}, {}) is no centre of the level {w} wide", below.q, below.r);
        let cell = self.cell(w, i, j, Some(below))?;
        // Over a hex ring of neighbours `w` apart Σdx² = Σdy² = 3w² and
        // Σdx·dy = 0, so the least squares plane's slope is each sum over
        // 3w².
        let (mut gx, mut gy) = (0.0, 0.0);
        for (di, dj) in DIRECTIONS {
            let dz = self.cell(w, i + di as i64, j + dj as i64, None).map_or(0.0, |n| n.z - cell.z);
            let (dx, dy) = hex_to_world(di * w as i32, dj * w as i32);
            gx += dz * dx;
            gy += dz * dy;
        }
        let spread = 3.0 * (w * w) as f64;
        Some((cell, (gx / spread, gy / spread)))
    }
}

impl WorldEvent for CarveEvent {
    fn name(&self) -> &str { "carving" }
    fn scale(&self) -> u32 { CARVE_CELL }
    fn max_influence(&self) -> u32 { CARVE_REACH.ceil() as u32 }

    /// Nothing to place: the rivers are the layer beneath's.
    fn deform(&self, _scope: &CellScope) {}

    /// Each site in reach of the cell.
    fn prepare(&self, scope: &CellScope) -> Box<dyn Any + Send + Sync> {
        let sites = scope.read::<SiteIndex>().map(|sites| sites.features().map(|site| (site.clone(), OnceLock::new())).collect()).unwrap_or_default();
        Box::new(Carving { seed: scope.seed(), below: scope.below(), sites, cells: DashMap::new() })
    }

    fn query(&self, q: i32, r: i32, below: &TileView, cell: &(dyn Any + Send + Sync), _seed: u64) -> Option<TileOutput> {
        let carving = cell.downcast_ref::<Carving>()?;
        let Some((cell, gradient)) = carving.ground(below) else {
            if below.elevation >= 0.0 {
                self.landless(q, r);
                return None;
            }
            return Some(TileOutput { water: Some(0.0), ..TileOutput::default() });
        };
        Some(TileOutput {
            elevation_delta: cell.z - below.elevation,
            fine: Some(cell.fine),
            gradient: (gradient.0 - below.gradient.0, gradient.1 - below.gradient.1),
            water: cell.water,
            fall: cell.fall,
            run: cell.run,
            wet: Some(cell.wet_parts),
            ..TileOutput::default()
        })
    }
}
