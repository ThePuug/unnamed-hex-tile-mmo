//! The rivers: each continent's, routed once over the whole of its site
//! and published for the carving above ([`super::carve`]).
//!
//! The layer reads the ground beneath it ([`CellScope::below`]) at the
//! vertices it routes on: the tile there as the layers under it compose
//! it, its height, its rock's erodibility, the plate it stands on and what
//! the sky gives it. It sees no layer's index and calls no layer's code:
//! what the layers beneath offer it rides on the tile (INV-009).
//!
//! A site's water is one thing, its routing a whole landmass's, so the
//! layer's cell is wide enough that a cell and its ring hold any site's
//! land whole ([`SITE_CELL`]): the cell a site stands in publishes its
//! water ([`SiteIndex`]), and it changes no tile itself.

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

use super::index::{CellId, CellIndex, IndexRegistry, Located};
use super::{lithology, motion, plates, scarp, sky, thickening, thrusting, tilt, Below, CellScope, Composite, TileOutput, TileView, WorldEvent, RING_CLEARANCE};
use crate::continents::{self, SiteId};
use crate::water::bake::Rivers;
use crate::water::{Bounds, Ground, Params, Point};
use crate::hex_to_world;

/// The ground beneath the rivers, as their routing reads it
/// ([`crate::water::Ground`]).
pub struct StackGround {
    below: Below,
    /// A probe's own stack, kept while its ground is read.
    _own: Option<Composite>,
}

impl Composite {
    /// The layers the water layer stands on: plates through the scarps,
    /// every layer that shapes the ground before water cuts it.
    pub fn base(seed: u64) -> Self {
        let mut composite = Self::new(seed);
        composite.add_event(Box::new(plates::PlateEvent::new()));
        composite.add_event(Box::new(tilt::TiltEvent::new()));
        composite.add_event(Box::new(motion::MotionEvent::new()));
        composite.add_event(Box::new(thrusting::ThrustingEvent::new()));
        composite.add_event(Box::new(sky::SkyEvent::new()));
        composite.add_event(Box::new(thickening::ThickeningEvent::new()));
        composite.add_event(Box::new(lithology::LithologyEvent::new()));
        composite.add_event(Box::new(scarp::ScarpEvent::new()));
        composite.core_mut().slopes = false;
        composite
    }
}

impl StackGround {
    /// The ground of a stack of the base layers of its own
    /// ([`Composite::base`]): for a probe that builds water's levels
    /// itself.
    pub fn new(seed: u64) -> Self {
        let own = Composite::base(seed);
        StackGround { below: own.ground(), _own: Some(own) }
    }

    /// The ground beneath the layer whose scope this is.
    fn under(scope: &CellScope) -> Self {
        StackGround { below: scope.below(), _own: None }
    }
}

impl Ground for StackGround {
    fn at(&self, q: i64, r: i64) -> Point {
        let view = self.below.tile(q as i32, r as i32);
        // Past every outline lies open ocean.
        let (age, ocean) = view.crust.map_or((0.0, true), |crust| (crust.age, !crust.continental));
        Point {
            height: view.elevation,
            erodibility: view.rock.map_or(1.0, |rock| rock.erodibility()),
            age,
            ocean,
            moisture: view.moisture.expect("the sky stands under the water"),
        }
    }

    fn height(&self, q: i64, r: i64) -> f64 {
        self.at(q, r).height
    }

    fn ocean(&self, q: i64, r: i64) -> bool {
        self.at(q, r).ocean
    }
}

/// How many of the top's cells of sea a site's top holds past every tile
/// its land may reach, the outlet its routing drains to.
pub const SEA_MARGIN: i64 = 2;

/// The water of a continent's site: its rivers, routed once over its land
/// and a margin of sea ([`top_bounds`]) the first time they are read
/// ([`crate::water::bake`]).
pub struct SiteWater {
    id: SiteId,
    seed: u64,
    p: Params,
    ground: &'static StackGround,
    /// The box its rivers are routed over, in world units.
    bounds: [f64; 4],
    rivers: OnceLock<Arc<Rivers>>,
}

impl SiteWater {
    /// A site's water on a stack of the base layers of its own: for a
    /// probe.
    pub fn new(seed: u64, id: SiteId) -> Self {
        SiteWater::with(seed, id, Params::default())
    }

    /// A site's water under parameters `p`, on a stack of the base layers
    /// of its own: for a probe.
    pub fn with(seed: u64, id: SiteId, p: Params) -> Self {
        // The ground lives as long as the process: the water reads it.
        SiteWater::on(Box::leak(Box::new(StackGround::new(seed))), seed, id, p).expect("a site with land")
    }

    /// The water of a site on `ground`, none for a site with no land.
    fn on(ground: &'static StackGround, seed: u64, id: SiteId, p: Params) -> Option<Self> {
        let (centre, half) = outlines_box(&top_bounds(seed, id)?);
        let (cx, cy) = hex_to_world(centre.0, centre.1);
        Some(SiteWater { id, seed, p, ground, bounds: [cx - half, cy - half, cx + half, cy + half], rivers: OnceLock::new() })
    }

    /// The site it is the water of.
    pub fn site(&self) -> SiteId {
        self.id
    }

    /// The site's rivers, routed first where they are not yet.
    pub fn rivers(&self) -> &Arc<Rivers> {
        self.rivers.get_or_init(|| {
            tracing::info!("site {:?}: routing its rivers", self.id);
            let started = std::time::Instant::now();
            let rivers = Rivers::new(self.ground, top_bounds(self.seed, self.id).expect("a site with land"), self.p);
            let b = rivers.baking;
            tracing::info!(
                "site {:?}: its rivers routed in {:.0} s over {} cells: the ground read in {:.0} s, routed in {:.0} s; {} river edges",
                self.id,
                started.elapsed().as_secs_f64(),
                b.cells,
                b.read,
                b.routed,
                b.rivers
            );
            Arc::new(rivers)
        })
    }
}

impl Located for Arc<SiteWater> {
    fn bounds(&self) -> [f64; 4] {
        self.bounds
    }
}

/// The water of every site standing in each cell of the layer.
#[derive(Default)]
pub struct SiteIndex {
    cells: HashMap<CellId, Vec<Arc<SiteWater>>>,
}

impl CellIndex for SiteIndex {
    type Cell = Vec<Arc<SiteWater>>;
    type Feature = Arc<SiteWater>;

    fn set(&mut self, cell: CellId, entry: Self::Cell) {
        self.cells.insert(cell, entry);
    }

    fn get(&self, cell: CellId) -> Option<&Self::Cell> {
        self.cells.get(&cell)
    }

    fn features(entry: &Self::Cell) -> impl Iterator<Item = &Arc<SiteWater>> {
        entry.iter()
    }
}

/// The width of the layer's cell, in tiles: one ring clears two sites'
/// spacing, further than the box of any site's top reaches from where the
/// site stands, so the cell a site stands in is in reach of every tile of
/// its land. EMPIRICAL: a site claims plates nearer it than any other
/// site, which bounds its land near one spacing, and its top's box is
/// wider than its land; each [`SiteWater`]'s box is checked against the
/// ring as it is made.
pub const SITE_CELL: u32 = (2.0 * continents::SITE_SPACING / RING_CLEARANCE) as u32 + 1;

/// The rivers as a layer of the stack: it publishes each site's water and
/// changes no tile.
pub struct WaterEvent {
    p: Params,
}

impl WaterEvent {
    pub fn new(p: Params) -> Self {
        WaterEvent { p }
    }
}

impl WorldEvent for WaterEvent {
    fn name(&self) -> &str { "rivers" }

    fn scale(&self) -> u32 { SITE_CELL }

    fn register_indexes(&self, registry: &mut IndexRegistry) {
        registry.pre_register::<SiteIndex>();
    }

    /// The water of every site standing in this cell, each on the ground
    /// beneath the layer. Nothing is built of it until a tile is read.
    fn deform(&self, scope: &CellScope) {
        let (lattice, cell, seed) = (scope.lattice(), scope.cell(), scope.seed());
        let (cq, cr) = lattice.cell_center(cell);
        let (cx, cy) = hex_to_world(cq, cr);
        let around = (2.0 * lattice.radius as f64 / continents::SITE_SPACING).ceil() as i32 + 1;
        let standing: Vec<SiteId> = crate::tectonic::cells_around(continents::site_cell_for(cx, cy), around)
            .into_iter()
            .filter(|&id| {
                let site = continents::site(id, seed);
                let (q, r) = crate::world_to_hex(site.wx, site.wy);
                lattice.cell_id(q, r) == cell
            })
            .collect();
        let clear = RING_CLEARANCE * lattice.radius as f64;
        let mut ground: Option<&'static StackGround> = None;
        let mut sites = Vec::new();
        for id in standing {
            // The ground lives as long as the process: the water reads it.
            let under = *ground.get_or_insert_with(|| Box::leak(Box::new(StackGround::under(scope))));
            let Some(water) = SiteWater::on(under, seed, id, self.p) else { continue };
            let site = continents::site(id, seed);
            let [x0, y0, x1, y1] = water.bounds;
            let far = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)].into_iter().map(|(x, y)| (x - site.wx).hypot(y - site.wy)).fold(0.0, f64::max);
            assert!(far <= clear, "site {id:?} reaches {far:.0} from where it stands and one ring clears {clear:.0}: the water layer's cell is too small");
            sites.push(Arc::new(water));
        }
        scope.publish::<SiteIndex>(sites);
    }

    /// Nothing of a tile is the rivers' own: the carving above cuts it.
    fn query(&self, _q: i32, _r: i32, _below: &TileView, _cell: &(dyn std::any::Any + Send + Sync), _seed: u64) -> Option<TileOutput> {
        None
    }
}

/// The water of a stack's sites, for the world viewer and the probes,
/// never the game (INV-009): a site's is found where it stands, its cell
/// made ready by a read of the tile there.
#[cfg(feature = "inspect")]
pub struct Waters<'a> {
    stack: &'a Composite,
}

#[cfg(feature = "inspect")]
impl Composite {
    /// The water of this stack's sites, where it has a water layer.
    pub fn waters(&self) -> Option<Waters<'_>> {
        self.with_indexes(|indexes| indexes.layer_of::<SiteIndex>()).map(|_| Waters { stack: self })
    }

    /// The rivers leaving each cell of the level `w` wide
    /// ([`Landmass::courses`]), each read from the water of the site of
    /// its centre tile; none over open sea or in a stack with no water.
    pub fn courses(&self, w: i64, cells: &[(i64, i64)]) -> Vec<Vec<crate::water::Course>> {
        let Some(waters) = self.waters() else { return vec![Vec::new(); cells.len()] };
        let mut by: HashMap<SiteId, Vec<usize>> = HashMap::new();
        for (x, &(i, j)) in cells.iter().enumerate() {
            if let Some(id) = waters.site_of((i * w) as i32, (j * w) as i32) {
                by.entry(id).or_default().push(x);
            }
        }
        let mut out = vec![Vec::new(); cells.len()];
        for (id, at) in by {
            let mine: Vec<(i64, i64)> = at.iter().map(|&x| cells[x]).collect();
            for (x, v) in at.into_iter().zip(waters.with(id, |site| site.rivers().courses(w, &mine))) {
                out[x] = v;
            }
        }
        out
    }
}

#[cfg(feature = "inspect")]
impl Waters<'_> {
    /// The site whose water holds the tile at (q, r); none over open sea.
    pub fn site_of(&self, q: i32, r: i32) -> Option<SiteId> {
        let (wx, wy) = hex_to_world(q, r);
        continents::land_site(wx, wy, self.stack.seed)
    }

    /// `f` over a site's water.
    pub fn with<R>(&self, id: SiteId, f: impl FnOnce(&SiteWater) -> R) -> R {
        let site = continents::site(id, self.stack.seed);
        let (q, r) = crate::world_to_hex(site.wx, site.wy);
        self.stack.tile_at(q, r);
        let found = self.stack.with_indexes(|indexes| {
            let index = indexes.get::<SiteIndex>().expect("a stack with water");
            index.cells.values().flatten().find(|held| held.id == id).cloned()
        });
        f(&found.expect("a site with land"))
    }

}

/// The top's bounds over a site's land: every cell holding a tile
/// `continents::land_site` can give the site, one whose position as the
/// plates are drawn lies within [`continents::LAND_REACH`] of a plate it
/// claimed, so within the warp's reach of that as the tiles stand
/// ([`plates::WARP_REACH`]), and [`SEA_MARGIN`] cells of sea past those,
/// the outlet. None for a site that claimed nothing.
pub fn top_bounds(seed: u64, id: SiteId) -> Option<Bounds> {
    let land = continents::land(id, seed);
    if land.polygons.is_empty() {
        return None;
    }
    let pad = continents::LAND_REACH + plates::WARP_REACH;
    let (x0, y0, x1, y1) = (land.lo.0 - pad, land.lo.1 - pad, land.hi.0 + pad, land.hi.1 + pad);
    // A tile's axial position is linear in the world's, so the box's
    // corners hold its least and greatest.
    let axial = [(x0, y0), (x1, y0), (x0, y1), (x1, y1)].map(|(x, y)| (x - y / crate::SQRT_3, 2.0 * y / crate::SQRT_3));
    let top = 729.0;
    let (lo_q, hi_q) = axial.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |a, p| (a.0.min(p.0), a.1.max(p.0)));
    let (lo_r, hi_r) = axial.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |a, p| (a.0.min(p.1), a.1.max(p.1)));
    // A tile rounds to a cell at most one either way of its quotient's.
    let m = SEA_MARGIN + 1;
    let lo = ((lo_q / top).floor() as i64 - m, (lo_r / top).floor() as i64 - m);
    let hi = ((hi_q / top).ceil() as i64 + m + 1, (hi_r / top).ceil() as i64 + m + 1);
    Some((729, lo, hi))
}

/// The tile at the middle of a top's bounds and how far either way of it,
/// in tiles, its thrust outlines are built: past every cell's tiles.
fn outlines_box(&(w, lo, hi): &Bounds) -> ((i32, i32), f64) {
    let corners = [(lo.0, lo.1), (hi.0, lo.1), (lo.0, hi.1), (hi.0, hi.1)].map(|(i, j)| hex_to_world((i * w) as i32, (j * w) as i32));
    let (x0, x1) = corners.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |a, c| (a.0.min(c.0), a.1.max(c.0)));
    let (y0, y1) = corners.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |a, c| (a.0.min(c.1), a.1.max(c.1)));
    let centre = crate::world_to_hex((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    (centre, (x1 - x0).max(y1 - y0) / 2.0 + w as f64)
}
