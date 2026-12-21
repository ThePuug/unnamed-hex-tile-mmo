//! # World Event System
//!
//! Two independent cascades:
//! - **Deform cascade** (index → index): structural work. Deform reads the
//!   indexes below and populates its own. It makes no tiles of its own
//!   layer or above; a layer whose structure stands on heights reads the
//!   ground beneath it at the points it needs ([`CellScope::below`]).
//! - **Query cascade** (tile → tile): single (q, r) resolves vertically through the
//!   stack. Each layer's `query()` computes one tile on demand. The framework
//!   remembers the tiles read lately, never every tile read.
//!
//! # Writing an event
//!
//! `query` runs per tile, on every tile the server streams and every tile a
//! summary samples. Everything below is a way of putting work there that does
//! not belong there, and every one of them has shipped at least once.
//!
//! The first two are enforced by the signature rather than by discipline —
//! `query` takes `below: &TileView` and no `IndexRegistry`, so neither is
//! expressible. They are stated anyway, because the reasons are what generalise.
//!
//! **Read the composite only at your own tile.** Resolving a neighbour costs
//! the whole stack beneath you, per tile. A layer needing a neighbourhood costs
//! N tiles per answer, which a dense reader amortises and a sparse one — an LoD
//! summary reads 7 tiles per hexagon — pays in full. If you need to know what
//! is around a tile, the layer that put it there publishes an index; read that.
//!
//! **Resolve per-cell work once per cell**, in `prepare`. Every tile in a cell
//! shares its cell, its ring, and the set of features reaching it. Walking the
//! ring, taking an index read lock, or building a `Vec` of candidates per tile
//! multiplies all of it by the tiles in a cell.
//!
//! **Deform writes your cell; prepare reads your ring.** `deform(L, C)` builds
//! L's indexes for C from layers below L, cascading them over C and its ring,
//! and writes entries lying in C alone — `CellScope::publish` takes no cell id,
//! so that half is enforced. It cannot see its own layer's ring: the cells
//! there may not be deformed yet, and folding whatever happens to be warm makes
//! the answer depend on visit order. Lower layers are deformed on demand: the
//! first read of a lower index through the scope deforms that layer's cells
//! under the footprint plus one ring, so a layer that reads nothing costs
//! nothing beneath it, and a layer that reads one index pays for that one.
//!
//! **A layer sees its neighbourhood and nothing past it.** An entry holds
//! located features, each lying where it lies, and never a value gathered
//! over a neighbourhood: a reader of one such entry would hold its
//! publisher's whole ring. A read yields only the features lying in the
//! reader's cell and its ring on its own lattice, so a coarser layer's cell
//! spreading far past that ring hands over none of what lies past it, and a
//! layer that needs a value further away needs a larger cell scale.
//!
//! `prepare(L, C)` reads L's own indexes over C plus exactly one ring, which
//! the framework guarantees is deformed by then. One ring is the entire budget
//! — `max_influence` asserts at setup that the cell scale is large enough for
//! one ring to suffice, and cannot buy a second. A layer needing wider reach
//! needs a larger cell scale. It cascades nothing and writes nothing. Anything
//! that must see its own layer's neighbours settled belongs here — that is the
//! whole reason the two phases are separate.
//!
//! **Publish what you know; never make a consumer infer it.** A headwall, a
//! channel wall, a closed basin — the layer that cut it knows where it is, and
//! a consumer that has to recover it by reading elevations around a tile is
//! doing far more work to get a worse answer. Publish a `CellIndex` and let
//! the framework own its lifecycle. Do not hang it off your own instance type
//! and make consumers reach through you for it.
//!
//! **Publish what you leave, and let a reader settle it.** A carve's intended
//! floor and the ground it actually leaves part company wherever a clamp or an
//! overlapping feature got there first, and a face that overstates its depth
//! tells the layer above to cut down to reach ground that was never taken. Your
//! `deform` can only know your own chain, so publish that and let whoever reads
//! the index composite it against the ring — the phase that is allowed to see
//! one.
//!
//! **Index published geometry spatially; never scan it.** A linear walk over
//! one instance's bowls or steps is fine at build time and is a per-tile cost
//! when a consumer does it. `HexSpatialGrid` with `insert_radius` over the
//! reach a consumer may ask about turns it into one lookup.
//!
//! **Measure before and after, against the same stack without your layer.**
//! `crates/world/tests/relief_probe.rs` shows the shape: contiguous chunk,
//! sparse sample, summary region, each read either side of the layer. A ratio
//! that only looks reasonable on the dense pattern is not a result.
//!
//! **A layer pays its own way.** When the measurement says a layer costs too
//! much, the fix is inside it: less read in `deform`, more resolved once in
//! `prepare`, less done in `query`. Never at the composite's boundary: no
//! trait method that lets the composite skip a layer, and no reader outside
//! the stack that reads a layer's index. A caller sees tiles and nothing else
//! (INV-009), and what a layer offers a caller rides on the tile.

pub mod carve;
pub mod climate;
pub mod den;
pub mod field;
pub mod forest;
pub mod index;
pub mod island;
pub mod water;
pub mod scarp;
pub mod sky;
pub mod lithology;
pub mod motion;
pub mod outcrop;
pub mod thickening;
pub mod thrusting;
pub mod plates;
pub mod tilt;

use std::any::Any;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use dashmap::DashMap;
use parking_lot::{MappedRwLockReadGuard, Mutex};

use common::{den::Site, Cover, HexLattice, Rock};

use crate::hex_to_world;
use crate::lattice::hex_distance;

pub use index::{CellId, CellIndex, IndexRegistry, Located};

// ══════════════════════════════════════════════════════════════════════════════
// World Event Composite Framework
// ══════════════════════════════════════════════════════════════════════════════

/// Per-tile output from a single event's query.
#[derive(Default, Clone)]
pub struct TileOutput {
    pub elevation_delta: f64,
    /// The ground's height before the layer rounded it to a level, where
    /// the layer rounds: what a surface is drawn through, the level being
    /// what stands on the map.
    pub fine: Option<f64>,
    /// How steeply `elevation_delta` climbs, in z-levels per world unit
    /// along x and y, where the layer makes ground steep enough to read.
    /// Composes by the sum, as the deltas do.
    pub gradient: (f64, f64),
    /// The height the surface of the water over this tile runs through,
    /// in z-levels, where the layer puts one: the level it stands at is
    /// this rounded, and a river's slopes between one level and the next.
    /// Surfaces compose by the highest: water covers what lies under it.
    pub water: Option<f64>,
    /// How far that water falls a tile along its course, in z-levels: a
    /// river's fall, and nothing where it stands still. Goes with the
    /// surface that covers the tile.
    pub fall: f64,
    /// The way that water runs, along its river's course: any length, and
    /// nowhere where it stands still. Goes with the surface that covers
    /// the tile.
    pub run: (f64, f64),
    /// The rock at the surface, where the layer knows it. A later layer's
    /// replaces an earlier one's.
    pub rock: Option<Rock>,
    /// What stands in the tile's seven slots, where a layer puts anything.
    /// A later layer's cover replaces an earlier one's.
    pub cover: Cover,
    /// The den site this tile is, where a layer says so
    pub den: Option<Site>,
    /// Which of the nine parts of the cell the read stands on lie under
    /// water above the sea, a bit to each, where a layer holds that cell.
    pub wet: Option<u16>,
    /// The plate the tile stands on, where a layer found it.
    pub crust: Option<Crust>,
    /// What the sky gives the tile ([`sky::sky_moisture`]), where a layer
    /// says.
    pub moisture: Option<f64>,
    /// Whether a road runs over the tile, where a layer lays one: ground
    /// kept clear of whatever would stand on it.
    pub road: bool,
    /// The floors under this tile, where a layer hollows the ground, each
    /// a tile of its own in the column: the height it runs through, in
    /// z-levels, and the level the rock over it begins at, a headroom
    /// (`common::grid::HEADROOM`) or more above it. Every layer's are
    /// kept.
    pub under: Vec<(f64, i32)>,
    /// Where the tile stands among the plates, where a layer found it. A
    /// later layer's replaces an earlier one's.
    pub(crate) stand: Option<thrusting::Stand>,
}

/// The plate a tile stands on: its age, none to one, and whether it is a
/// continent's or the ocean's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crust {
    pub age: f64,
    pub continental: bool,
}

/// Read-only composite view at a single tile.
#[derive(Clone)]
pub struct TileView {
    pub q: i32,
    pub r: i32,
    /// The width of the water layer level the read stands on, the level whose
    /// cell is centred on the tile: 1 for the tile's own ground.
    pub w: i64,
    pub wx: f64,
    pub wy: f64,
    pub elevation: f64,
    /// The ground's height before it was rounded to `elevation`, as
    /// [`TileOutput::fine`]; None where no layer rounded it.
    pub fine: Option<f64>,
    /// How steeply the ground climbs, as [`TileOutput::gradient`], summed
    /// over the layers beneath.
    pub gradient: (f64, f64),
    /// Whether a layer's slope reaches any reader: not in a stack whose
    /// ground the water layer draws, its slope standing in for theirs, nor in
    /// the ground the water layer reads, heights alone. A layer whose slope
    /// would reach no one reports none.
    pub slopes: bool,
    /// The highest water surface any layer below put over this tile.
    pub water: Option<f64>,
    /// How far that water falls a tile along its course, as
    /// [`TileOutput::fall`]: nothing over still water.
    pub fall: f64,
    /// The way that water runs, as [`TileOutput::run`].
    pub run: (f64, f64),
    /// The rock at the surface, as [`TileOutput::rock`].
    pub rock: Option<Rock>,
    /// What stands in the tile's seven slots.
    pub cover: Cover,
    /// The den site this tile is, as [`TileOutput::den`].
    pub den: Option<Site>,
    /// Which parts of the cell the read stands on lie under water, as
    /// [`TileOutput::wet`]; None where no layer holds that cell.
    pub wet: Option<u16>,
    /// The plate the tile stands on, as [`TileOutput::crust`]; None past
    /// every plate's outline, which is open ocean.
    pub crust: Option<Crust>,
    /// What the sky gives the tile, as [`TileOutput::moisture`].
    pub moisture: Option<f64>,
    /// Whether a road runs over the tile, as [`TileOutput::road`].
    pub road: bool,
    /// The floors under the tile, as [`TileOutput::under`], in no order.
    pub under: Vec<(f64, i32)>,
    /// Where the tile stands among the plates, as [`TileOutput::stand`]:
    /// for the layers above the one that found it, so a plate is looked up
    /// once a tile.
    pub(crate) stand: Option<thrusting::Stand>,
}

impl TileView {
    fn on(w: i64, q: i32, r: i32) -> Self {
        let (wx, wy) = hex_to_world(q, r);
        TileView { q, r, w, wx, wy, elevation: 0.0, fine: None, gradient: (0.0, 0.0), slopes: true, water: None, fall: 0.0, run: (0.0, 0.0), rock: None, cover: Cover::NONE, den: None, wet: None, crust: None, moisture: None, road: false, under: Vec::new(), stand: None }
    }

    fn compose(&mut self, out: &TileOutput) {
        self.elevation += out.elevation_delta;
        self.fine = out.fine.or(self.fine);
        self.gradient.0 += out.gradient.0;
        self.gradient.1 += out.gradient.1;
        if let Some(w) = out.water {
            if self.water.is_none_or(|v| w >= v) {
                self.fall = out.fall;
                self.run = out.run;
            }
            self.water = Some(self.water.map_or(w, |v| v.max(w)));
        }
        if out.rock.is_some() {
            self.rock = out.rock;
        }
        if !out.cover.is_empty() {
            self.cover = out.cover;
        }
        if out.den.is_some() {
            self.den = out.den;
        }
        if out.wet.is_some() {
            self.wet = out.wet;
        }
        if out.crust.is_some() {
            self.crust = out.crust;
        }
        if out.moisture.is_some() {
            self.moisture = out.moisture;
        }
        self.road |= out.road;
        self.under.extend(&out.under);
        if out.stand.is_some() {
            self.stand.clone_from(&out.stand);
        }
    }
}

impl TileView {
    /// How steep the ground is: the gradient's length, in z-levels per
    /// world unit.
    pub fn grade(&self) -> f64 {
        self.gradient.0.hypot(self.gradient.1)
    }
}

/// How far apart [`gradient_of`] reads a layer's own height: half a tile,
/// short of any feature a tile can show and long enough to read the slope
/// a tile's neighbours would.
pub const GRADIENT_STEP: f64 = 0.5;

/// The gradient of a layer's own height `f` at a position where it is
/// `here`, read off `f` a step along x and along y. A layer reads its own
/// function, never the composite, so no neighbour tile is resolved.
pub fn gradient_of(wx: f64, wy: f64, here: f64, f: impl Fn(f64, f64) -> f64) -> (f64, f64) {
    ((f(wx + GRADIENT_STEP, wy) - here) / GRADIENT_STEP, (f(wx, wy + GRADIENT_STEP) - here) / GRADIENT_STEP)
}

// ── CellScope ───────────────────────────────────────────────────────────────

/// The cell a layer is being evaluated for, the neighbourhood it may read,
/// and the only cell it may write.
///
/// Reads reach exactly the neighbourhood, the cell and its ring on the
/// layer's own lattice: [`CellScope::read`] hands out a [`Neighbourhood`],
/// never the index, and a neighbourhood yields the features lying in it and
/// nothing else, however far past it the cells holding them spread. Writes
/// reach only the cell: [`CellScope::publish`]
/// takes no cell id, so a layer physically cannot record an entry against
/// another cell. It has no way to name one.
///
/// That matters because an index keyed by which feature *produced* an entry,
/// rather than which ground it lies on, cannot be settled by anyone: the cell
/// that produced it may not be able to see everything that acts on it, and the
/// cell that owns the ground never knew it existed. Keeping writes inside the
/// footprint keeps those two the same cell.
pub struct CellScope<'a> {
    cell: CellId,
    layer: usize,
    lattice: &'a HexLattice,
    composite: &'a Arc<Core>,
    seed: u64,
}

/// The ground beneath a layer: every layer under it composed at a tile,
/// and nothing of its own or above. What a layer whose structure stands on
/// heights reads them through, water above all, which cannot be routed
/// without the ground it runs on. It is the one stack's ground, the cells
/// it builds the same every reader shares, and a layer may keep it past
/// its structural pass to read the points it comes to need: a point's
/// ground is the same whenever it is read.
#[derive(Clone)]
pub struct Below {
    core: std::sync::Weak<Core>,
    layers: usize,
}

impl Below {
    /// The tile at (q, r) as the layers beneath compose it.
    pub fn tile(&self, q: i32, r: i32) -> TileView {
        let core = self.core.upgrade().expect("a stack outlives what its layers publish");
        core.compose(self.layers, 1, q, r, |_, _| {})
    }
}

impl<'a> CellScope<'a> {
    /// The ground beneath this layer ([`Below`]).
    pub fn below(&self) -> Below {
        Below { core: Arc::downgrade(self.composite), layers: self.layer }
    }

    pub fn cell(&self) -> CellId { self.cell }
    pub fn seed(&self) -> u64 { self.seed }

    /// This layer's cell lattice, for reaching a neighbourhood of cells.
    pub fn lattice(&self) -> &HexLattice { self.lattice }

    /// Where this cell's reads may land: the cell and its ring.
    pub fn region(&self) -> Region {
        Region::of(self.lattice, self.cell)
    }

    /// Read an index over this cell's neighbourhood. A lower layer's cells
    /// under this cell's footprint plus one ring are deformed first, so the
    /// read is complete: a lower layer is deformed on demand by the reads
    /// that need it, and a layer that reads nothing costs nothing beneath
    /// it. This layer's own index is never deformed from here — its ring is
    /// `prepare`'s to read, and it is deformed before `prepare` runs.
    pub fn read<T: CellIndex>(&self) -> Option<Neighbourhood<'_, T>> {
        let cells = self.source_cells::<T>();
        self.composite.indexes.get::<T>().map(|index| Neighbourhood { index, cells, region: self.region() })
    }

    /// The cells of `T`'s own lattice a read may take features from — its
    /// footprint plus one ring, which is exactly the set the cascade
    /// deformed. Asking for it deforms them without taking the index's
    /// lock, so a layer can deform every index it reads before holding any
    /// of them.
    pub fn source_cells<T: CellIndex>(&self) -> Vec<CellId> {
        self.composite.deform_under::<T>(self.layer, self.lattice, self.cell);
        // The index's lattice is the lattice of the layer that fills it.
        let other = self.composite.indexes.layer_of::<T>().map_or(self.lattice, |layer| &self.composite.lattices[layer]);
        footprint_plus_ring(self.lattice, self.cell, other)
    }

    /// Record this cell's entry. There is deliberately no way to say which
    /// cell: it is always the one being evaluated.
    pub fn publish<T: CellIndex>(&self, entry: T::Cell) {
        self.composite.indexes.get_or_create::<T>().set(self.cell, entry);
    }
}

/// An index as one cell sees it: the features lying in the cell and its
/// ring, from the entries of the cells its footprint and one ring translate
/// to on the index's lattice, and no others. A cell of a coarser layer
/// spreads far past the reader's ring, and what lies past it is withheld;
/// a layer needing a value there needs a larger cell scale.
pub struct Neighbourhood<'a, T: CellIndex> {
    index: MappedRwLockReadGuard<'a, T>,
    cells: Vec<CellId>,
    region: Region,
}

impl<T: CellIndex> Neighbourhood<'_, T> {
    /// Every feature lying in the neighbourhood.
    pub fn features(&self) -> impl Iterator<Item = &T::Feature> + '_ {
        self.cells
            .iter()
            .filter_map(|&id| self.index.get(id))
            .flat_map(|entry| T::features(entry))
            .filter(|f| self.region.meets(f.bounds()))
    }

    /// The feature `pick` finds in `cell`'s entry, where `cell` is one the
    /// neighbourhood reads and the feature lies in it: a keyed lookup, for
    /// an index whose entry finds a feature by key.
    pub fn find(&self, cell: CellId, pick: impl FnOnce(&T::Cell) -> Option<&T::Feature>) -> Option<&T::Feature> {
        if !self.cells.contains(&cell) {
            return None;
        }
        self.index.get(cell).and_then(pick).filter(|f| self.region.meets(f.bounds()))
    }
}

/// A cell and its ring, as the ground their tiles cover: the seven
/// hexagons of a lattice's neighbourhood, each grown by the half tile a
/// tile's ground spans past its centre.
#[derive(Clone, Debug)]
pub struct Region {
    hexagons: [Hexagon; 7],
    centre: (f64, f64),
    /// Past this from the centre nothing of the region lies.
    outer: f64,
}

/// One cell's hexagon: its corners in turn, and its circle and the circle
/// it holds.
#[derive(Clone, Copy, Debug)]
struct Hexagon {
    corners: [(f64, f64); 6],
    centre: (f64, f64),
    inner: f64,
    outer: f64,
}

/// The six axial directions in turn around a hexagon.
const AROUND: [(i32, i32); 6] = [(1, 0), (1, -1), (0, -1), (-1, 0), (-1, 1), (0, 1)];

impl Region {
    /// The neighbourhood of `cell` on `lattice`.
    pub fn of(lattice: &HexLattice, cell: CellId) -> Self {
        let hexagon = |id: CellId| {
            let (cq, cr) = lattice.cell_center(id);
            let centre = hex_to_world(cq, cr);
            let r = lattice.radius as f64 + 0.5;
            let corners = AROUND.map(|(dq, dr)| {
                let (x, y) = hex_to_world(cq + dq, cr + dr);
                (centre.0 + (x - centre.0) * r, centre.1 + (y - centre.1) * r)
            });
            Hexagon { corners, centre, inner: r * 0.866_025_403_784_438_6, outer: r }
        };
        let ring = lattice.neighbor_cells(cell);
        let hexagons: [Hexagon; 7] = std::array::from_fn(|i| hexagon(if i == 0 { cell } else { ring[i - 1] }));
        let centre = hexagons[0].centre;
        let outer = hexagons.iter().map(|h| (h.centre.0 - centre.0).hypot(h.centre.1 - centre.1) + h.outer).fold(0.0, f64::max);
        Region { hexagons, centre, outer }
    }

    /// Whether anything of a box `[x0, y0, x1, y1]` lies in the region.
    pub fn meets(&self, b: [f64; 4]) -> bool {
        if box_to_point(b, self.centre) > self.outer {
            return false;
        }
        self.hexagons.iter().any(|h| h.meets(b))
    }
}

impl Hexagon {
    fn meets(&self, b: [f64; 4]) -> bool {
        let near = box_to_point(b, self.centre);
        if near > self.outer {
            return false;
        }
        if near <= self.inner {
            return true;
        }
        let box_corners = [(b[0], b[1]), (b[2], b[1]), (b[2], b[3]), (b[0], b[3])];
        let inside = |p: (f64, f64)| {
            let mut sign = 0.0;
            for i in 0..6 {
                let (a, c) = (self.corners[i], self.corners[(i + 1) % 6]);
                let cross = (c.0 - a.0) * (p.1 - a.1) - (c.1 - a.1) * (p.0 - a.0);
                if cross * sign < 0.0 {
                    return false;
                }
                if cross != 0.0 {
                    sign = cross;
                }
            }
            true
        };
        let in_box = |p: (f64, f64)| p.0 >= b[0] && p.0 <= b[2] && p.1 >= b[1] && p.1 <= b[3];
        if self.corners.iter().any(|&c| in_box(c)) || box_corners.iter().any(|&c| inside(c)) {
            return true;
        }
        (0..6).any(|i| (0..4).any(|j| segments_cross(self.corners[i], self.corners[(i + 1) % 6], box_corners[j], box_corners[(j + 1) % 4])))
    }
}

/// How far a box `[x0, y0, x1, y1]` lies from a point: nothing inside it.
fn box_to_point(b: [f64; 4], p: (f64, f64)) -> f64 {
    let dx = (b[0] - p.0).max(p.0 - b[2]).max(0.0);
    let dy = (b[1] - p.1).max(p.1 - b[3]).max(0.0);
    dx.hypot(dy)
}

/// Whether segments `a`–`b` and `c`–`d` share a point, or lie on one line:
/// a read errs toward the feature it might need.
fn segments_cross(a: (f64, f64), b: (f64, f64), c: (f64, f64), d: (f64, f64)) -> bool {
    let turn = |p: (f64, f64), q: (f64, f64), r: (f64, f64)| (q.0 - p.0) * (r.1 - p.1) - (q.1 - p.1) * (r.0 - p.0);
    let (d1, d2, d3, d4) = (turn(c, d, a), turn(c, d, b), turn(a, b, c), turn(a, b, d));
    ((d1 > 0.0) != (d2 > 0.0) || d1 == 0.0 || d2 == 0.0) && ((d3 > 0.0) != (d4 > 0.0) || d3 == 0.0 || d4 == 0.0)
}

// ── WorldEvent trait ────────────────────────────────────────────────────────

/// A world event with separate structural (deform) and tile (query) passes.

/// **Deform**: structural work. Reads the indexes below, places this layer's
/// features, populates its own indexes. Never materializes tiles.

/// **Query**: resolves a single tile on demand. Uses own indexes + composed tile
/// from all layers below. Framework caches the result.
pub trait WorldEvent: Send + Sync {
    fn name(&self) -> &str;
    fn scale(&self) -> u32;

    /// The furthest a feature originating at a point in this event's cell can
    /// affect terrain, in world units.

    /// **This does not decide what the framework deforms, and nothing reads it
    /// but one assertion.** A cell always reads itself plus one ring; there is
    /// no way to ask for more. What this declares is whether the cell scale is
    /// large enough for that ring to be sufficient — the containment proof for
    /// the event, checked at `add_event` and never consulted again.

    /// If it does not fit, the answer is a larger cell scale. Reaching further
    /// is not on the menu: a layer that folds over origins it cannot see caches
    /// terrain that is wrong for the life of the composite, and an index read
    /// against an undeformed cell returns empty rather than failing, so nothing
    /// reports it.
    fn max_influence(&self) -> u32 { 0 }

    /// Pre-register index types this event writes during deform.
    /// Called once during `Composite::add_event()`. Events call
    /// `registry.pre_register::<MyIndex>()` for each index they create.
    fn register_indexes(&self, _registry: &mut IndexRegistry) {}

    /// Structural work: read the indexes below through [`CellScope`], place
    /// this layer's features, publish them. The only tiles it may read are
    /// the ground beneath this layer, a point at a time
    /// ([`CellScope::below`]): never its own layer's or one above, which
    /// would read what is not settled.

    /// Runs before this cell's neighbours are guaranteed to exist, so anything
    /// needing to see them belongs in [`WorldEvent::prepare`], not here.
    fn deform(&self, scope: &CellScope);

    /// Everything a query may read beyond its own tile, resolved once for the
    /// cell that contains it.

    /// Run on the first query into a cell, after the framework has deformed the
    /// whole neighbourhood this layer is scoped to — so an index read here sees
    /// the complete cell-plus-ring set whatever order cells were visited in,
    /// which is the only place a fold over that neighbourhood is both complete
    /// and order-independent.

    /// Nothing resolved here may be resolved per tile instead. Every tile in
    /// the cell shares it, so a ring walk, an index read lock or an allocation
    /// left in `query` is multiplied by the tiles in a cell.
    fn prepare(&self, _scope: &CellScope) -> Box<dyn Any + Send + Sync> {
        Box::new(())
    }

    /// Tiles of one of this layer's cells about to be read together on the
    /// level `w` wide, `cell` what [`WorldEvent::prepare`] built for it: for
    /// a layer that builds ground by the area, to build theirs as one.
    /// Reading them without it gives the same tiles.
    fn warm(&self, _w: i64, _tiles: &[(i32, i32)], _cell: &(dyn Any + Send + Sync)) {}

    /// Resolve a single tile. Returns None if this event contributes nothing
    /// at this position.

    /// `below` is the composed tile **at this position and nowhere else**. A
    /// layer that needs to know what surrounds a tile reads it from an index
    /// the layer that put it there published: resolving a neighbour through
    /// the composite costs the whole stack beneath, per tile, and a consumer
    /// that samples sparsely pays it in full.

    /// `cell` is what [`WorldEvent::prepare`] built, downcast to the event's
    /// own type.
    fn query(
        &self,
        q: i32, r: i32,
        below: &TileView,
        cell: &(dyn Any + Send + Sync),
        seed: u64,
    ) -> Option<TileOutput>;
}

// ── Metrics ─────────────────────────────────────────────────────────────────

/// Atomic hit/miss counters. Lock-free, safe for concurrent access.
/// Counters are cumulative lifetime totals; console computes rates.
struct HitCounters {
    hits: AtomicU64,
    misses: AtomicU64,
}

impl HitCounters {
    fn new() -> Self {
        Self { hits: AtomicU64::new(0), misses: AtomicU64::new(0) }
    }
    fn record(&self, hit: bool) {
        if hit {
            self.hits.fetch_add(1, Relaxed);
        } else {
            self.misses.fetch_add(1, Relaxed);
        }
    }
    fn hits(&self) -> u64 { self.hits.load(Relaxed) }
    fn misses(&self) -> u64 { self.misses.load(Relaxed) }
}

/// Snapshot of event metrics for external consumption.
pub struct EventMetricsSnapshot {
    /// Tiles the composite holds, at most [`RECENT_TILES`].
    pub visible: usize,
    pub tile_hits: u64,
    pub tile_misses: u64,
    pub layers: Vec<LayerMetricsSnapshot>,
}

pub struct LayerMetricsSnapshot {
    pub name: String,
    /// The layer's cell radius, in tiles: what one of its cells covers.
    pub scale: u32,
    /// Cells the layer has deformed: a gauge of its coverage. Nothing is
    /// ever evicted.
    pub indexed: usize,
    pub cell_hits: u64,
    pub cell_misses: u64,
    /// What the layer's own code has cost in each phase. A lower layer's
    /// deform that a read here pulled in is that layer's, and is counted
    /// in `pulled` as well.
    #[cfg(feature = "inspect")]
    pub deform: Spent,
    /// As `deform`.
    #[cfg(feature = "inspect")]
    pub prepare: Spent,
    /// As `deform`.
    #[cfg(feature = "inspect")]
    pub query: Spent,
    /// The cells of each layer beneath that this layer's reads deformed,
    /// from `deform` or `prepare`, by that layer's place in the stack, and
    /// the time they took, all they pulled in turn included. A cell no
    /// layer pulled was deformed by the tiles themselves.
    #[cfg(feature = "inspect")]
    pub pulled: Vec<Spent>,
}

/// How many times something ran and the time spent in it.
#[cfg(feature = "inspect")]
#[derive(Clone, Copy, Default)]
pub struct Spent {
    pub count: u64,
    pub time: std::time::Duration,
}

#[cfg(feature = "inspect")]
#[derive(Default)]
struct SpentCounter {
    count: AtomicU64,
    nanos: AtomicU64,
}

#[cfg(feature = "inspect")]
impl SpentCounter {
    fn add(&self, time: std::time::Duration) {
        self.count.fetch_add(1, Relaxed);
        self.nanos.fetch_add(time.as_nanos() as u64, Relaxed);
    }
    fn spent(&self) -> Spent {
        Spent { count: self.count.load(Relaxed), time: std::time::Duration::from_nanos(self.nanos.load(Relaxed)) }
    }
}

#[derive(Clone, Copy)]
enum Phase {
    Deform,
    Prepare,
    Query,
}

/// One layer's cost, as [`LayerMetricsSnapshot`] reports it.
#[cfg(feature = "inspect")]
struct LayerClock {
    phases: [SpentCounter; 3],
    /// Indexed by the lower layer deformed: a read only ever deforms
    /// beneath the reader.
    pulled: Vec<SpentCounter>,
}

#[cfg(feature = "inspect")]
impl LayerClock {
    fn new(layer: usize) -> Self {
        Self { phases: Default::default(), pulled: (0..layer).map(|_| SpentCounter::default()).collect() }
    }
}

#[cfg(feature = "inspect")]
thread_local! {
    /// The phases running on this thread, innermost last: the layer each
    /// runs for and the time the phases nested in it have taken. A phase
    /// nests only through a read deforming a lower layer, and the world
    /// spawns no work, so a thread's nesting is one cascade's.
    static RUNNING: std::cell::RefCell<Vec<(usize, std::time::Duration)>> = const { std::cell::RefCell::new(Vec::new()) };
}

// ── Cell Cache (concurrent) ─────────────────────────────────────────────────

/// The `other`-lattice cells a cell of `lattice` may read: everything
/// overlapping its footprint, plus exactly one ring.
///
/// This is the one-ring rule in code, and it is the only implementation: the
/// deform cascade and `CellScope::source_cells` both call it. Two copies of
/// the arithmetic drift, and the one that asks for a cell nobody deformed
/// gets a silent-empty read, never a failure.
///
/// Two hex balls share a tile exactly when their centres are within the sum of
/// their radii in hex distance. That test is exact and costs a subtraction,
/// where walking the footprint costs one visit per tile — 9.7M of them in a
/// radius-1800 cell.
///
/// The search ball only has to be wide enough to hold every candidate: a cell
/// centre at lattice distance k sits at least `k·step − r_other` away in hex
/// distance, `step` being the least hex distance a lattice step covers. That
/// is along a diagonal, not to a neighbour: `v1 + v2` is two steps and only
/// `3R + 2` long, so `step` is `(3R² + 3R + 1) / (2R + 1)`, about `1.5R`
/// where a neighbour sits `2R + 1` away. Nothing past that k can touch. The exact test discards the rest. Bounding the *search*
/// that way is not the same as charging both circumradii to the *answer* —
/// doing that is what turned equal-scale hops into two rings where the geometry
/// needs none.
pub(super) fn footprint_plus_ring(
    lattice: &HexLattice,
    cell_id: CellId,
    other: &HexLattice,
) -> Vec<CellId> {
    let centre = lattice.cell_center(cell_id);
    let touch = (lattice.radius + other.radius) as i32;

    let r_other = other.radius as f64;
    let step = (3.0 * r_other * r_other + 3.0 * r_other + 1.0) / (2.0 * r_other + 1.0);
    let search = ((touch as f64 + r_other) / step).floor() as u32 + 1;

    let mut out: HashSet<CellId> = HashSet::new();
    for id in other.cells_within_distance(other.cell_id(centre.0, centre.1), search) {
        if hex_distance(other.cell_center(id), centre) <= touch {
            out.extend(other.cells_within_distance(id, 1));
        }
    }
    out.into_iter().collect()
}

/// What one ring of cells clears, as a multiple of the cell radius: what
/// [`one_ring_clearance`] measures at `add_event`, restated so an event can
/// derive its cell scale from its reach, since a const cannot call the
/// measurement. The assertion at `add_event` catches a restatement gone
/// stale.
pub const RING_CLEARANCE: f64 = 1.268;

/// The furthest a feature may reach from its origin and still be folded by
/// every cell it touches, given that a cell reads exactly one ring.
///
/// A feature originating in cell C is offered to `prepare(D)` only when D is C
/// or one of C's six neighbours. So the reach one ring buys is the clearance
/// between C and the nearest cell at lattice distance 2 — a feature that
/// crosses that gap lands in ground whose cell will never see it.
///
/// A hex ball of radius R is a regular hexagon of circumradius R with corners
/// on the hex axes, so its support radius in direction θ is `R·cos(δ)` for δ
/// the angle to the nearest corner. Two cells offset by `v` are separated by
/// `|v| − 2·h(θ_v)`. Measured, this settles at ≈ 1.268·R for any R above a
/// handful of tiles.
fn one_ring_clearance(lattice: &HexLattice) -> f64 {
    fn support(r: f64, theta: f64) -> f64 {
        let sixty = std::f64::consts::PI / 3.0;
        let delta = (theta.rem_euclid(sixty) - sixty * 0.5).abs();
        r * delta.cos()
    }

    let origin = (0, 0);
    let centre = lattice.cell_center(origin);
    let (cx, cy) = hex_to_world(centre.0, centre.1);
    let ring1 = lattice.cells_within_distance(origin, 1);
    let r = lattice.radius as f64;

    let mut gap = f64::MAX;
    for id in lattice.cells_within_distance(origin, 2) {
        if ring1.contains(&id) { continue; }
        let c = lattice.cell_center(id);
        let (dx, dy) = hex_to_world(c.0, c.1);
        let (vx, vy) = (dx - cx, dy - cy);
        gap = gap.min(vx.hypot(vy) - 2.0 * support(r, vy.atan2(vx)));
    }
    gap
}

struct CellCache {
    /// The cells deformed. Nothing is evicted.
    cells: DashMap<CellId, ()>,
    /// Per-cell deform serialization locks (double-checked locking).
    deform_locks: DashMap<CellId, Arc<Mutex<()>>>,
    /// What `prepare` built for a cell, kept for every tile in it.
    contexts: DashMap<CellId, Arc<dyn Any + Send + Sync>>,
    /// Cells whose ring has been deformed. Lets the hot path settle for a
    /// single lookup instead of re-walking the ring on every tile in the cell.
    neighbourhood_ready: DashMap<CellId, ()>,
    /// Deform hits and misses: a cell found deformed against one deformed.
    metrics: HitCounters,
    #[cfg(feature = "inspect")]
    clock: LayerClock,
}

impl CellCache {
    fn new(#[cfg_attr(not(feature = "inspect"), allow(unused))] layer: usize) -> Self {
        Self {
            cells: DashMap::new(),
            contexts: DashMap::new(),
            deform_locks: DashMap::new(),
            neighbourhood_ready: DashMap::new(),
            metrics: HitCounters::new(),
            #[cfg(feature = "inspect")]
            clock: LayerClock::new(layer),
        }
    }

    fn has(&self, cell_id: CellId) -> bool {
        self.cells.contains_key(&cell_id)
    }

    /// Get the per-cell deform lock (create if needed). Returns cloned Arc
    /// so the DashMap ref is released before locking.
    fn deform_lock(&self, cell_id: CellId) -> Arc<Mutex<()>> {
        self.deform_locks
            .entry(cell_id)
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    }

    fn mark_deformed(&self, cell_id: CellId) {
        self.cells.insert(cell_id, ());
    }
}

/// How many composed tiles [`Composite::tile_at`] remembers before it
/// forgets them all. A tile is read by several accessors in turn, the
/// height, the water, the cover and the den, while a few thousand are in
/// flight at once; a whole area read once gains nothing from more, and
/// every tile kept is memory held for the life of the composite.
pub const RECENT_TILES: usize = 65_536;

// ── Composite ───────────────────────────────────────────────────────────────

/// No global Mutex. Cell caches use DashMap + per-cell deform locks.
/// IndexRegistry uses interior RwLock. All methods take `&self`.
pub struct Composite {
    core: Arc<Core>,
    /// The tiles read lately, composed, at most [`RECENT_TILES`] of them.
    tiles: DashMap<(i64, i32, i32), TileView>,
    /// Tile hits and misses: a tile found cached against one queried.
    metrics: HitCounters,
}

/// The layers and what they have built: what composes a tile, shared with
/// every [`Below`] a layer keeps.
pub struct Core {
    events: Vec<Box<dyn WorldEvent>>,
    lattices: Vec<HexLattice>,
    cell_caches: Vec<CellCache>,
    indexes: IndexRegistry,
    seed: u64,
    /// Whether its layers' slopes reach any reader ([`TileView::slopes`]).
    slopes: bool,
}

impl std::ops::Deref for Composite {
    type Target = Arc<Core>;
    fn deref(&self) -> &Arc<Core> {
        &self.core
    }
}

impl Composite {
    pub fn new(seed: u64) -> Self {
        Self {
            core: Arc::new(Core { events: Vec::new(), lattices: Vec::new(), cell_caches: Vec::new(), indexes: IndexRegistry::new(), seed, slopes: true }),
            tiles: DashMap::new(),
            metrics: HitCounters::new(),
        }
    }

    /// The layers, to add one: before the stack is first read, when no
    /// layer has yet been handed the ground beneath it.
    fn core_mut(&mut self) -> &mut Core {
        Arc::get_mut(&mut self.core).expect("layers are added before the stack is read")
    }

    /// The ground every layer of this stack composes, as a layer above
    /// them all would read it: for a probe that builds on a stack of its
    /// own.
    pub fn ground(&self) -> Below {
        Below { core: Arc::downgrade(&self.core), layers: self.events.len() }
    }

    /// The geology's layers alone, their ground not cut by water: for the
    /// world viewer to set beside the geology, never the game.
    #[cfg(feature = "inspect")]
    pub fn stack_alone(seed: u64) -> Self {
        Self::layered(seed, None)
    }

    /// Tiles about to be read together on the level `w` wide, each a
    /// centre of that level: every layer is told its own cells' share
    /// ([`WorldEvent::warm`]), so one that builds ground by the area
    /// builds theirs as one, where reading them one by one would build it
    /// a block or two at a time.
    pub fn warm_on(&self, w: i64, tiles: &[(i32, i32)]) {
        for layer in 0..self.events.len() {
            let mut by: HashMap<CellId, Vec<(i32, i32)>> = HashMap::new();
            for &(q, r) in tiles {
                by.entry(self.lattices[layer].cell_id(q, r)).or_default().push((q, r));
            }
            for (cell, tiles) in by {
                self.ensure_query_neighbourhood(layer, cell);
                let ctx = self.cell_context(layer, cell);
                self.events[layer].warm(w, &tiles, &*ctx);
            }
        }
    }

    /// The tiles of `coords` made ready together, as a chunk reads them.
    pub fn warm(&self, coords: &[(i32, i32)]) {
        self.warm_on(1, coords);
    }

    /// The cells of the level `w` tiles wide at `cells`, each centred on
    /// tile `(i, j)·w`, made ready together: the summaries `w` wide, as
    /// [`SummarySource::cell`](common::summary::SummarySource::cell) reads
    /// them, or the ground under the parts of summaries three times as
    /// wide, as [`Composite::tile_on`] stands them on it.
    pub fn warm_level(&self, w: i64, cells: &[(i64, i64)]) {
        let tiles: Vec<(i32, i32)> = cells.iter().map(|&(i, j)| ((i * w) as i32, (j * w) as i32)).collect();
        self.warm_on(w, &tiles);
    }

    /// The cells of a summary level `w` tiles wide, centred on tiles
    /// `(i, j)·w`, as the stack composes each: its height, the height its
    /// surface runs through, its water's surface where it holds water,
    /// and which of its nine parts stand under water above the sea, a bit
    /// to each. None where no layer holds the level's cell there
    /// ([`TileView::wet`]).
    pub fn level(&self, w: i64, cells: &[(i64, i64)]) -> Vec<Option<(f64, f64, Option<f64>, u16)>> {
        cells
            .iter()
            .map(|&(i, j)| {
                let view = self.tile_on(w, (i * w) as i32, (j * w) as i32);
                view.wet.map(|wet| (view.elevation, view.fine.unwrap_or(0.0), view.water, wet))
            })
            .collect()
    }

    /// The world's stack. The server, the viewer and every probe of the
    /// whole world build it here, so what any of them reads is what the
    /// world generates.
    pub fn standard(seed: u64) -> Self {
        let mut composite = Self::new(seed);
        composite.add_event(Box::new(island::IslandEvent::new()));
        composite.add_event(Box::new(outcrop::OutcropEvent::new()));
        composite.add_event(Box::new(den::DenEvent::new()));
        composite
    }

    /// The geology: plates, ranges, rock and the water cutting them by `p`,
    /// with what stands on that ground. No world the game serves; the
    /// world viewer and the probes of those layers build it.
    pub fn geology(seed: u64, p: crate::water::Params) -> Self {
        Self::layered(seed, Some(p))
    }

    /// The geology's layers, water cutting the ground by `water` where it
    /// is given: it stands after every layer that shapes the ground and
    /// before those that stand on it.
    fn layered(seed: u64, water: Option<crate::water::Params>) -> Self {
        let mut composite = Self::new(seed);
        composite.add_event(Box::new(plates::PlateEvent::new()));
        composite.add_event(Box::new(tilt::TiltEvent::new()));
        composite.add_event(Box::new(motion::MotionEvent::new()));
        composite.add_event(Box::new(thrusting::ThrustingEvent::new()));
        composite.add_event(Box::new(sky::SkyEvent::new()));
        composite.add_event(Box::new(thickening::ThickeningEvent::new()));
        composite.add_event(Box::new(lithology::LithologyEvent::new()));
        composite.add_event(Box::new(scarp::ScarpEvent::new()));
        if let Some(p) = water {
            composite.add_event(Box::new(water::WaterEvent::new(p)));
            composite.add_event(Box::new(carve::CarveEvent::new()));
        }
        composite.core_mut().slopes = water.is_none();
        composite.add_event(Box::new(outcrop::OutcropEvent::new()));
        composite.add_event(Box::new(forest::ForestEvent::new()));
        composite.add_event(Box::new(den::DenEvent::new()));
        composite
    }

    pub fn add_event(&mut self, event: Box<dyn WorldEvent>) {
        let core = self.core_mut();
        let lattice = HexLattice::new(event.scale());

        // Containment: one ring has to cover everything this event's features
        // can reach. Nothing else in the framework reads `max_influence` — if
        // the scale is too small the answer is a bigger cell, because reading
        // a second ring is not expressible.
        let clearance = one_ring_clearance(&lattice);
        let influence = event.max_influence() as f64;
        assert!(
            influence <= clearance,
            "event '{}' declares max_influence {} at cell scale {}, but one ring of \
             that scale only covers {:.0}. Raise the scale to at least {} — the ring \
             does not move.",
            event.name(),
            event.max_influence(),
            lattice.radius,
            clearance,
            (influence * lattice.radius as f64 / clearance).ceil() as u32,
        );

        // Pre-register indexes declared by this event (HashMap frozen after init)
        core.indexes.set_registering_layer(core.events.len());
        event.register_indexes(&mut core.indexes);
        core.cell_caches.push(CellCache::new(core.events.len()));
        core.lattices.push(lattice);
        core.events.push(event);
    }

    /// Get the final tile state at (q, r): how anything outside the stack
    /// reads the world (INV-009). Lazily triggers deform + query cascades.
    /// Thread-safe: no global lock. Per-cell deform locks serialize cold cells.
    pub fn tile_at(&self, q: i32, r: i32) -> TileView {
        self.tile_on(1, q, r)
    }

    /// The tile at (q, r) standing on the ground of the water layer's level `w`
    /// wide, whose cell is centred there: what a summary three times as
    /// wide reads its part at, so a far summary's cover stands on the
    /// ground it is drawn at and never builds the tiles under it. (q, r)
    /// is a centre of the level; at `w` = 1 this is [`Composite::tile_at`].
    pub fn tile_on(&self, w: i64, q: i32, r: i32) -> TileView {
        let _span = tracing::info_span!("tile_at").entered();

        if let Some(view) = self.tiles.get(&(w, q, r)) {
            self.metrics.record(true);
            return view.clone();
        }
        self.metrics.record(false);

        let view = self.compose(self.events.len(), w, q, r, |_, _| {});
        if self.tiles.len() >= RECENT_TILES {
            self.tiles.clear();
        }
        self.tiles.insert((w, q, r), view.clone());
        view
    }

    /// Each layer's own output at (q, r), as its query returned it before
    /// the composite folded it in, named and in the order the stack runs
    /// them, with the tile they compose to: for the world viewer and the
    /// probes, never the game, which reads tiles (INV-009). The cascade
    /// runs afresh; the tile cache is neither read nor filled.
    #[cfg(feature = "inspect")]
    pub fn outputs_at(&self, q: i32, r: i32) -> (TileView, Vec<(&str, Option<TileOutput>)>) {
        let mut outputs = Vec::with_capacity(self.events.len());
        let view = self.compose(self.events.len(), 1, q, r, |layer, out| outputs.push((self.events[layer].name(), out)));
        (view, outputs)
    }

    /// Batch-materialize tiles. No global lock — each tile_at is independent.
    pub fn tiles_at(&self, coords: &[(i32, i32)]) -> HashMap<(i32, i32), TileView> {
        coords.iter().map(|&(q, r)| ((q, r), self.tile_at(q, r))).collect()
    }

    /// Elevation as a discrete z-level. Every layer works in z already —
    /// the substrate's depths, the tilt's amplitude and the orogen's ceiling
    /// are all stated in z — so this rounds rather than converts.
    pub fn elevation_at(&self, q: i32, r: i32) -> i32 {
        self.tile_at(q, r).elevation.round() as i32
    }

    /// A tile's ground: the level [`Composite::elevation_at`] gives, and
    /// the height its surface runs through, which a layer that rounds its
    /// ground to levels kept ([`TileView::fine`]).
    pub fn ground_at(&self, q: i32, r: i32) -> common::grid::Ground {
        Self::ground_of(&self.tile_at(q, r))
    }

    /// The tiles under a column's ground, highest first: the floors of
    /// what is hollow beneath it, each its ground and the level the rock
    /// over it begins at.
    pub fn under_at(&self, q: i32, r: i32) -> Vec<(common::grid::Ground, i32)> {
        let mut under: Vec<_> = self.tile_at(q, r).under.iter().map(|&(floor, roof)| (Self::ground_through(floor.round() as i32, Some(floor)), roof)).collect();
        under.sort_unstable_by(|a, b| b.0.z.cmp(&a.0.z));
        under
    }

    fn ground_of(view: &TileView) -> common::grid::Ground {
        Self::ground_through(view.elevation.round() as i32, view.fine)
    }

    /// Ground at level `z` whose surface runs through `fine`, held to
    /// within the half level about `z` that rounds to it.
    fn ground_through(z: i32, fine: Option<f64>) -> common::grid::Ground {
        let steps = fine.filter(|f| f.is_finite()).map_or(0.0, |f| ((f - z as f64) * common::grid::Ground::FINE).round());
        common::grid::Ground { z, fine: steps.clamp(-128.0, 127.0) as i8 }
    }

    /// The surface water stands at over a tile as a z-level, or None where
    /// the tile is dry. Surface and ground round to the same steps, and a
    /// surface at a step covers the tiles below it and leaves the tiles at
    /// it dry, so ground under less than half a step of water is dry. The
    /// sea is the one water held to no step: it stands at zero over all
    /// the ground below zero, as it is drawn, or the half level of shelf
    /// under it would be called land.
    pub fn water_at(&self, q: i32, r: i32) -> Option<i32> {
        Self::water_of(&self.tile_at(q, r))
    }

    /// The water over a tile as it is drawn and floated on: its surface,
    /// the level [`Composite::water_at`] gives and the height it runs
    /// through, a river's sloping floor, which rounds to that level; and
    /// the way it runs, along its river's course. Water that stands
    /// level, a lake's and the sea's, runs through its level and nowhere.
    pub fn water_through_at(&self, q: i32, r: i32) -> Option<common::grid::Water> {
        let view = self.tile_at(q, r);
        Self::water_of(&view).map(|level| common::grid::Water::running(Self::ground_through(level, view.water), view.run))
    }

    fn water_of(view: &TileView) -> Option<i32> {
        let surface = view.water?.round() as i32;
        let under_the_sea = surface == 0 && view.elevation < 0.0;
        (surface > view.elevation.round() as i32 || under_the_sea).then_some(surface)
    }

    /// What stands in a tile's slots.
    pub fn cover_at(&self, q: i32, r: i32) -> Cover {
        self.tile_at(q, r).cover
    }

    /// What stands in a tile's slots on the ground of the level `w` wide
    /// ([`Composite::tile_on`]).
    pub fn cover_on(&self, w: i64, q: i32, r: i32) -> Cover {
        self.tile_on(w, q, r).cover
    }

    /// The den site this tile is, where it is one: its ground, and its
    /// place in its colony.
    pub fn den_at(&self, q: i32, r: i32) -> Option<Site> {
        self.tile_at(q, r).den
    }

    /// Access the IndexRegistry directly (no lock needed — interior
    /// mutability): for the world viewer and the probes, never the game,
    /// which reads tiles (INV-009).
    #[cfg(feature = "inspect")]
    pub fn with_indexes<R>(&self, f: impl FnOnce(&IndexRegistry) -> R) -> R {
        f(&self.indexes)
    }

    /// A snapshot of the counters for external reporting: the tiles held,
    /// and the hits and misses of the tile cache and of each layer's
    /// deform, and under `inspect` what each layer's phases cost. The
    /// counters are cumulative lifetime totals and nothing is drained; the
    /// reader computes rates between two snapshots.
    pub fn drain_metrics(&self) -> EventMetricsSnapshot {
        let visible = self.tiles.len();

        let tile_hits = self.metrics.hits();
        let tile_misses = self.metrics.misses();

        let layers: Vec<LayerMetricsSnapshot> = self.events.iter().zip(&self.cell_caches).map(|(event, cache)| {
            LayerMetricsSnapshot {
                name: event.name().to_string(),
                scale: event.scale(),
                indexed: cache.cells.len(),
                cell_hits: cache.metrics.hits(),
                cell_misses: cache.metrics.misses(),
                #[cfg(feature = "inspect")]
                deform: cache.clock.phases[Phase::Deform as usize].spent(),
                #[cfg(feature = "inspect")]
                prepare: cache.clock.phases[Phase::Prepare as usize].spent(),
                #[cfg(feature = "inspect")]
                query: cache.clock.phases[Phase::Query as usize].spent(),
                #[cfg(feature = "inspect")]
                pulled: cache.clock.pulled.iter().map(SpentCounter::spent).collect(),
            }
        }).collect();

        EventMetricsSnapshot { visible, tile_hits, tile_misses, layers }
    }

}

impl Core {
    /// The tile at (q, r) on the level `w` wide through the first `layers`
    /// layers of the stack: each one's neighbourhood deformed, then each
    /// queried over the
    /// composite of those below it, `each` handed what it returned.
    fn compose(self: &Arc<Self>, layers: usize, w: i64, q: i32, r: i32, mut each: impl FnMut(usize, Option<TileOutput>)) -> TileView {
        {
            let _s = tracing::debug_span!("deform").entered();
            for layer in 0..layers {
                let cell_id = self.lattices[layer].cell_id(q, r);
                self.ensure_query_neighbourhood(layer, cell_id);
            }
        }

        let mut view = TileView::on(w, q, r);
        view.slopes = self.slopes;
        let _s = tracing::debug_span!("query").entered();
        for layer in 0..layers {
            let cell_id = self.lattices[layer].cell_id(q, r);
            // `view` already holds the composite of every layer below,
            // which is the whole of what a query may read besides its
            // own cell context.
            let ctx = self.cell_context(layer, cell_id);
            let _s = tracing::debug_span!("event_query", event = self.events[layer].name()).entered();
            let out = self.timed(layer, Phase::Query, || self.events[layer].query(q, r, &view, &*ctx, self.seed));
            if let Some(out) = &out {
                view.compose(out);
            }
            each(layer, out);
        }
        view
    }

    /// Run one phase of `layer`, its time charged to the layer's own code
    /// less the phases nested in it, and a deform charged as well to the
    /// layer whose read pulled it in.
    #[cfg(feature = "inspect")]
    fn timed<R>(self: &Arc<Self>, layer: usize, phase: Phase, f: impl FnOnce() -> R) -> R {
        RUNNING.with_borrow_mut(|running| running.push((layer, std::time::Duration::ZERO)));
        let start = std::time::Instant::now();
        let out = f();
        let spent = start.elapsed();
        let (nested, reader) = RUNNING.with_borrow_mut(|running| {
            let (_, nested) = running.pop().expect("a phase pops what it pushed");
            let reader = running.last_mut().map(|(reader, inner)| {
                *inner += spent;
                *reader
            });
            (nested, reader)
        });
        let clock = &self.cell_caches[layer].clock;
        clock.phases[phase as usize].add(spent.saturating_sub(nested));
        if let (Phase::Deform, Some(reader)) = (phase, reader) {
            self.cell_caches[reader].clock.pulled[layer].add(spent);
        }
        out
    }

    #[cfg(not(feature = "inspect"))]
    #[inline(always)]
    fn timed<R>(self: &Arc<Self>, _layer: usize, _phase: Phase, f: impl FnOnce() -> R) -> R {
        f()
    }

    // ── Deform cascade (per-cell double-checked locking) ────────────────────

    /// Deform every cell `layer` is allowed to read for a tile in `cell_id` —
    /// its own cell and one ring. Never more: an event needing wider reach
    /// needs a larger cell scale, which `max_influence` checks at setup.

    /// Without this, a query reading a neighbouring cell's index sees whatever
    /// happens to be warm. The result is cached, so a tile materialized while
    /// a neighbour was cold stays wrong for the life of the composite, and two
    /// processes that touched tiles in a different order disagree about the
    /// terrain for the same seed.
    fn ensure_query_neighbourhood(self: &Arc<Self>, layer: usize, cell_id: CellId) {
        // Every tile in a cell shares one neighbourhood, and cells are never
        // evicted, so walking the ring once per cell is enough. Without this
        // gate the ring walk lands on the per-tile hot path and costs a Vec
        // allocation plus seven lookups on every query.
        if self.cell_caches[layer].neighbourhood_ready.contains_key(&cell_id) {
            return;
        }
        for cell in self.lattices[layer].cells_within_distance(cell_id, 1) {
            self.ensure_deformed(layer, cell);
        }
        self.cell_caches[layer].neighbourhood_ready.insert(cell_id, ());
    }


    /// What this layer resolved once for the cell, building it if this is the
    /// first tile to ask.
    ///
    /// Only ever called after [`Composite::ensure_query_neighbourhood`], which
    /// is what lets `prepare` fold over the whole cell-plus-ring set: at deform
    /// time the ring may be cold, so a fold there would depend on the order
    /// cells were visited in.
    fn cell_context(self: &Arc<Self>, layer: usize, cell_id: CellId) -> Arc<dyn Any + Send + Sync> {
        if let Some(c) = self.cell_caches[layer].contexts.get(&cell_id) {
            return c.clone();
        }
        let scope = CellScope {
            cell: cell_id,
            layer,
            lattice: &self.lattices[layer],
            composite: self,
            seed: self.seed,
        };
        let built: Arc<dyn Any + Send + Sync> = Arc::from(self.timed(layer, Phase::Prepare, || self.events[layer].prepare(&scope)));
        self.cell_caches[layer].contexts.insert(cell_id, built.clone());
        built
    }

    /// Deform the cells of `T`'s layer under `cell` of `lattice`, plus one
    /// ring, so an index read over them is complete. The reading layer's own
    /// index, or a higher one, is never deformed from here.
    fn deform_under<T: CellIndex>(self: &Arc<Self>, reader: usize, lattice: &HexLattice, cell: CellId) {
        let Some(layer) = self.indexes.layer_of::<T>() else { return };
        if layer >= reader {
            return;
        }
        for sub_cell in footprint_plus_ring(lattice, cell, &self.lattices[layer]) {
            self.ensure_deformed(layer, sub_cell);
        }
    }

    fn ensure_deformed(self: &Arc<Self>, layer: usize, cell_id: CellId) {
        // Fast path: already deformed
        if self.cell_caches[layer].has(cell_id) {
            self.cell_caches[layer].metrics.record(true);
            return;
        }

        // Slow path: acquire per-cell deform lock
        let lock = self.cell_caches[layer].deform_lock(cell_id);
        let _guard = lock.lock();

        // Recheck after acquiring lock (another task may have deformed it)
        if self.cell_caches[layer].has(cell_id) {
            self.cell_caches[layer].metrics.record(true);
            return;
        }
        self.cell_caches[layer].metrics.record(false);

        // Lower layers are deformed on demand: a read of their index through
        // the scope deforms their cells under this footprint plus one ring
        // first. Nothing is deformed for a read that never happens.
        let _s = tracing::debug_span!("event_deform", event = self.events[layer].name()).entered();

        // Deform: populate indexes only
        let scope = CellScope {
            cell: cell_id,
            layer,
            lattice: &self.lattices[layer],
            composite: self,
            seed: self.seed,
        };
        self.timed(layer, Phase::Deform, || self.events[layer].deform(&scope));

        self.cell_caches[layer].mark_deformed(cell_id);
    }
}

/// Every tile is there: one materialisation serves the height, the water
/// and the cover.
impl common::summary::SummarySource for Composite {
    fn sample(&self, q: i32, r: i32) -> Option<common::summary::TileSample> {
        let view = self.tile_at(q, r);
        Some(common::summary::TileSample { z: view.elevation.round() as i32, water: Self::water_of(&view), cover: view.cover })
    }

    fn cover(&self, w: i64, q: i32, r: i32) -> Option<Cover> {
        Some(self.cover_on(w, q, r))
    }

    fn cell(&self, r: u32, sq: i32, sr: i32) -> Option<(common::grid::Ground, u16)> {
        let w = common::summary::scale(r) as i64;
        if w < 3 {
            return None;
        }
        // A summary's parts are its cell's children, in the same order
        // (`summary_parts_are_the_waters_children`).
        let Some((z, fine, water, wet)) = self.level(w, &[(sq as i64, sr as i64)]).pop().flatten() else {
            // A cell no water layer holds, open sea or a shore past a site's
            // land, is read from its parts at their own level, as its
            // covers are: its tiles would build the ground under each.
            let (cq, cr) = common::summary::center_tile(r, sq, sr);
            let parts = common::summary::part_offsets(r).map(|(dq, dr)| {
                let view = self.tile_on(w / 3, cq + dq, cr + dr);
                common::summary::TileSample { z: view.elevation.round() as i32, water: Self::water_of(&view), cover: view.cover }
            });
            let (z, wet) = common::summary::ground_of(&parts);
            return Some((common::grid::Ground::level(z), wet));
        };
        let ground = z.round() as i32;
        let surface = water.map(|s| s.round() as i32).filter(|&s| s > ground && s > 0);
        // Under water the summary is level a step below the surface, and
        // says so; dry, its ground runs through the cell's own height.
        Some(match surface {
            Some(s) => (common::grid::Ground::level(s - 1), wet | common::summary::UNDER),
            None => (Self::ground_through(ground, Some(fine)), wet),
        })
    }
}

#[cfg(test)]
mod tests {
    /// A summary's parts are the water layer's children of its cell, in the
    /// water layer's order, so the water layer's wet bits are the summary's.
    #[test]
    fn summary_parts_are_the_waters_children() {
        for r in [1, 4, 13, 40] {
            let d = common::summary::scale(r) as i64 / 3;
            let parts = common::summary::part_offsets(r).map(|(dq, dr)| (dq as i64, dr as i64));
            assert_eq!(parts, crate::water::geom::CHILD_OFFSETS.map(|(oi, oj)| (oi * d, oj * d)), "the parts at r={r}");
        }
    }

    use super::*;

    /// The grade a read reports is the slope of the ground drawn at its
    /// level: the plane through the heights of its six neighbours on that
    /// level, `w` apart, at the tiles and at a coarser level alike.
    #[test]
    fn the_grade_is_the_plane_through_the_neighbours_drawn() {
        // The world over an island, and the geology over a range's flank.
        let stacks = [(Composite::standard(0x9E3779B97F4A7C15), (965, 9_595)), (Composite::geology(0x9E3779B97F4A7C15, crate::water::Params::default()), (104_289, -4_677))];
        let mut steep = 0;
        for (w, (c, about)) in [1i64, 27].into_iter().flat_map(|w| stacks.iter().map(move |stack| (w, stack))) {
            for (dq, dr) in (-120..=120).step_by(11).flat_map(|dq| (-120..=120).step_by(11).map(move |dr| (dq, dr))) {
                let (q, r) = (((about.0 + dq * w as i32) / w as i32) * w as i32, ((about.1 + dr * w as i32) / w as i32) * w as i32);
                let v = c.tile_on(w, q, r);
                let (mut gx, mut gy) = (0.0, 0.0);
                for (aq, ar) in crate::lattice::DIRECTIONS {
                    let (dx, dy) = hex_to_world(aq * w as i32, ar * w as i32);
                    let dz = c.tile_on(w, q + aq * w as i32, r + ar * w as i32).elevation - v.elevation;
                    gx += dz * dx;
                    gy += dz * dy;
                }
                let spread = 3.0 * (w * w) as f64;
                let plane = (gx / spread, gy / spread);
                assert!(
                    (v.gradient.0 - plane.0).abs() < 1e-9 && (v.gradient.1 - plane.1).abs() < 1e-9,
                    "({q}, {r}) at {w}: grade {:?}, the neighbours' plane {plane:?}",
                    v.gradient
                );
                steep += usize::from(plane.0.hypot(plane.1) > 0.5);
            }
        }
        assert!(steep > 50, "only {steep} reads about the spawn climb half a step a tile");
    }

    /// The translation onto another lattice holds every cell touching the
    /// footprint, and their ring, however much finer the other lattice is:
    /// the same set a search wide enough to hold everything finds.
    #[test]
    fn footprint_plus_ring_misses_nothing_at_any_ratio() {
        for (big, small) in [(7416u32, 70u32), (21415, 1012), (9464, 1012), (1800, 9), (600, 70), (70, 600)] {
            let (lattice, other) = (HexLattice::new(big), HexLattice::new(small));
            let cell = lattice.cell_id(104_289, -4_677);
            let centre = lattice.cell_center(cell);
            let touch = (big + small) as i32;
            let wide = 2 * touch as u32 / small + 4;
            let mut expected: HashSet<CellId> = HashSet::new();
            for id in other.cells_within_distance(other.cell_id(centre.0, centre.1), wide) {
                if hex_distance(other.cell_center(id), centre) <= touch {
                    expected.extend(other.cells_within_distance(id, 1));
                }
            }
            let got: HashSet<CellId> = footprint_plus_ring(&lattice, cell, &other).into_iter().collect();
            assert_eq!(got, expected, "radius {big} onto radius {small}: {} of {} cells missing", expected.difference(&got).count(), expected.len());
        }
    }

    /// Records which cells the framework deforms, so the one-ring contract can
    /// be checked without paying for real terrain generation.
    struct ReachProbe {
        deformed: Arc<parking_lot::Mutex<Vec<CellId>>>,
    }

    impl WorldEvent for ReachProbe {
        fn name(&self) -> &str { "reach-probe" }
        fn scale(&self) -> u32 { 32 }

        fn deform(&self, scope: &CellScope) {
            let cell_id = scope.cell();
            self.deformed.lock().push(cell_id);
        }

        fn query(
            &self, _q: i32, _r: i32, _b: &TileView,
            _c: &(dyn Any + Send + Sync), _s: u64,
        ) -> Option<TileOutput> { None }
    }

    /// Every event gets its own cell and one ring — seven cells — whatever it
    /// would prefer. There is no declaration that widens it, which is the point:
    /// a layer folding over origins it cannot see caches the wrong tile forever,
    /// and which tile depends on access order.
    #[test]
    fn every_event_gets_exactly_one_ring() {
        let deformed = Arc::new(parking_lot::Mutex::new(Vec::new()));
        let mut c = Composite::new(1);
        c.add_event(Box::new(ReachProbe { deformed: deformed.clone() }));
        c.tile_at(0, 0);
        assert_eq!(deformed.lock().len(), 7, "an event deforms its own cell and one ring");
    }

    /// The ring walk must not land on the per-tile hot path: every tile in a
    /// cell shares one neighbourhood, so it is deformed once, not per tile.
    #[test]
    fn query_neighbourhood_is_walked_once_per_cell() {
        let deformed = Arc::new(parking_lot::Mutex::new(Vec::new()));
        let mut c = Composite::new(1);
        c.add_event(Box::new(ReachProbe { deformed: deformed.clone() }));

        // Many tiles inside one radius-32 cell.
        for q in -5..=5 {
            for r in -5..=5 {
                c.tile_at(q, r);
            }
        }

        assert_eq!(
            deformed.lock().len(),
            7,
            "neighbourhood re-walked per tile instead of once per cell"
        );
    }

    #[derive(Default)]
    struct Marks(HashMap<CellId, ()>);

    /// A mark lies nowhere a box can miss.
    struct Mark;

    impl Located for Mark {
        fn bounds(&self) -> [f64; 4] { [f64::MIN, f64::MIN, f64::MAX, f64::MAX] }
    }

    impl CellIndex for Marks {
        type Cell = ();
        type Feature = Mark;
        fn set(&mut self, cell: CellId, entry: ()) { self.0.insert(cell, entry); }
        fn get(&self, cell: CellId) -> Option<&()> { self.0.get(&cell) }
        fn features(_entry: &()) -> impl Iterator<Item = &Mark> { std::iter::empty() }
    }

    /// Publishes a mark in every cell it deforms.
    struct Marker;

    impl WorldEvent for Marker {
        fn name(&self) -> &str { "marker" }
        fn scale(&self) -> u32 { 32 }
        fn register_indexes(&self, registry: &mut IndexRegistry) { registry.pre_register::<Marks>(); }
        fn deform(&self, scope: &CellScope) { scope.publish::<Marks>(()); }
        fn query(&self, _q: i32, _r: i32, _b: &TileView, _c: &(dyn Any + Send + Sync), _s: u64) -> Option<TileOutput> { None }
    }

    /// Reads the marks under each cell it deforms, at a coarser scale.
    struct MarkReader;

    impl WorldEvent for MarkReader {
        fn name(&self) -> &str { "mark-reader" }
        fn scale(&self) -> u32 { 96 }
        fn deform(&self, scope: &CellScope) { scope.source_cells::<Marks>(); }
        fn query(&self, _q: i32, _r: i32, _b: &TileView, _c: &(dyn Any + Send + Sync), _s: u64) -> Option<TileOutput> {
            Some(TileOutput { elevation_delta: 1.0, ..Default::default() })
        }
    }

    /// A lower layer's cells are each charged once: to the tile, for the
    /// ring its own query needs, or to the layer whose read deformed it.
    #[cfg(feature = "inspect")]
    #[test]
    fn a_deform_is_charged_to_the_read_that_pulled_it() {
        let mut c = Composite::new(1);
        c.add_event(Box::new(Marker));
        c.add_event(Box::new(MarkReader));
        c.tile_at(0, 0);
        let m = c.drain_metrics();
        let (marker, reader) = (&m.layers[0], &m.layers[1]);
        assert_eq!(marker.deform.count as usize, marker.indexed);
        assert!(reader.pulled[0].count > 0, "the reader's ring reaches past the marker's");
        assert_eq!(reader.pulled[0].count + 7, marker.deform.count, "the tile deforms the marker's own cell and ring");
        assert!(m.layers.iter().all(|l| l.query.count == 1));
    }

    /// Each layer's output is what its query returned, the tile their fold.
    #[cfg(feature = "inspect")]
    #[test]
    fn outputs_are_each_layers_own() {
        let mut c = Composite::new(1);
        c.add_event(Box::new(Marker));
        c.add_event(Box::new(MarkReader));
        let (view, outputs) = c.outputs_at(5, -3);
        assert_eq!(outputs.iter().map(|(name, _)| *name).collect::<Vec<_>>(), ["marker", "mark-reader"]);
        assert!(outputs[0].1.is_none());
        assert_eq!(outputs[1].1.as_ref().map(|o| o.elevation_delta), Some(1.0));
        assert_eq!(view.elevation, c.tile_at(5, -3).elevation);
    }

    /// Two layers at the same cell scale share a lattice, so a cell's
    /// footprint on the other is itself and the translation is exactly its
    /// ring: seven cells, at any radius.
    #[test]
    fn equal_scale_layers_do_not_enumerate_whole_cells() {
        for radius in [32, 1800, plates::GRAPH_CELL_SCALE] {
            let l = HexLattice::new(radius);
            let c = l.cell_id(3000, 2000);
            assert_eq!(footprint_plus_ring(&l, c, &l).len(), 7, "radius {radius}");
        }
    }
}
