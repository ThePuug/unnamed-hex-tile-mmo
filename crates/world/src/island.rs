//! The islands: the world, one island to a cell, each solved from a
//! cloud of points.
//!
//! Each cell has a seat, a place near its middle, and a tile is the ground
//! of the seat nearest it. An island reaches from its seat to within half
//! a strait of the line midway to each seat beside it, less the bays in
//! its shore, so no more than a strait lies between two islands; a cell in
//! a few is open sea in an island's place.
//!
//! An island's **cloud** is its shore and its points ([`Cloud`]): each
//! point a place inside the shore, a height, a width and what it is
//! ([`Kind`]), a peak, a landing, a den or a crag,
//! every one of them drawn from the world's seed and the island's cell
//! with no regard to any other. Nothing in the cloud is arranged; making
//! ground of it is the solver's work ([`Island::solve`]), and the same
//! cloud solves to the same ground.
//!
//! **Ground.** Every point owns a **plateau**: the ground stands level
//! at the point's height wherever the point is the nearest, its outline
//! straying in the plan ([`STRAY`]), so a plateau has no hollow side and
//! no spur. Two plateaus meet at a **face**, a straight band about the
//! line midway between their points ([`BAND`]). A plateau stands at its
//! height and down its face toward every lower one, and the ground at a
//! place is the highest standing there: plateaus of one height are one,
//! and an island is blocks of ground, each with an outline of its own,
//! never a hill cut in rings. Only the sea's bed slopes, each stretch of
//! it down a run from the shore to the floor off it.
//!
//! **Land.** A plateau stands in low ledges that wander, each a jump
//! tall ([`TREAD`]), so no hollow among them holds a walker, and rolls
//! unstepped in sloped
//! country, the ledges shrinking into it ([`MELT`]). A face is cut whole
//! into a few slabs of one height ([`FACE`]) from the ledge at its foot
//! to the ledge at its brow, each with a bench before the next
//! ([`LEDGE`]), and sheer where it has room for none; in sloped country
//! it is as wide as a slope ([`SLOPE`]) and is left to slope where that
//! is walked. In stretches the land has **brows**: every face's edge
//! stands further out than it lies ([`JUT`]), the land beneath it a
//! tile of its own under the slab's where it has the room ([`SPAN`])
//! and rock where it has not, under a higher slab too.
//!
//! A point is a **flat**: the ground about it stands level at its height
//! as far as it is wide, its edge wandering, or to where another point is
//! nearer, and is one piece. A landing's is bare, for whatever comes to
//! live there, which the world knows nothing of; a crag's holds its
//! boulders, every slot rock at its core and thinning to scattered stones
//! at its edge ([`Island::cover_at`]).
//! So whatever the world holds is a point the solver resolved, walked
//! to by a way like any other, and nothing is laid over the solved
//! ground.
//!
//! **Ways.** A way is a chain of places from one point to another, each a
//! walk from the next ([`GRADE`]). The solver joins every point to the
//! rest by ways, each from a point already joined or from anywhere along
//! a way, taking first those that ask the least made: straight where the
//! two ends are far enough apart for their heights, in legs across the
//! line between them where they are not, and where neither runs clear,
//! wound inside the rock under the higher end, each lap under the last.
//! A way may wall off a point none comes to yet: the tree of ways is
//! grown again from that point, and the one that joins the most stands.
//! Two points may be drawn too close for a way to both, and one is left
//! without. From the tree one more way comes down to the shore, so all
//! that is joined is walked to from the sea.
//! A way runs clear of the ways laid before it, but where one passes a
//! headroom and more over the other ([`APART`]), and of every flat but
//! the one it ends on, but where it passes that far under.
//!
//! A stride of a way is ground where the land through the ways stands no
//! roof over it: it owns a plateau as a point does, at the platform
//! nearest its height ([`PLATFORM`]), so a climb is a few broad platforms
//! with the way sloping across them, and never a cut through a face.
//! Where the land does stand a roof over it, or another way passes over
//! it, the stride is under ground: a tile of its own in its column
//! beneath the one above, with its headroom and an arch of rock over it.
//! Where such a way comes out from under, the land stands open over it.
//! And where the land or the sea lies a span's height under a stride
//! ([`SPAN`]), the way stands over it as a span of rock, open beneath.
//! The ground within a way's width is level across and its tiles are
//! kept clear.
//!
//! **Water.** A spring is a point too. Its water is poured over the
//! solved tiles, under a roof as in the open, and runs over the lowest
//! ground first, winding where the ground is level ([`WINDS`]), down to
//! the sea, or to the mouth of a way through the rock, where it goes in
//! and is gone: a river in a bed a level deep that falls where the land
//! does. Where no lower ground lies beside
//! it the water stands, a lake as high as its brim, and runs on from
//! there, as it does from wherever a river falls. The land is never cut
//! for it ([`Island::flooded`]). A way a river crosses comes down to a
//! ford through its bed, a walk all the way.
//!
//! **Woods.** The land of some points is wooded: a wood spreads from the
//! point over the ground as far as was drawn for it, and stops at a
//! cliff, at water and at the sand ([`Island::wooded`]). Nothing says why
//! one point's land is wooded and the next one's open. Ways and flats
//! are clear of trees, so a flat in a wood is a clearing, and open ground
//! holds a tree here and there.
//!
//! The sea is the ground below zero, with its surface at zero.

use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet, VecDeque};
use std::f64::consts::PI;
use std::sync::OnceLock;

use common::corner::{parted, Bend};
use common::den::Habitat;
use common::grid::{walked, HEADROOM, JUMP};
use common::{Content, Cover, HexLattice, Rock, SITES, TILE_SLOTS};

use crate::exact::Exact;
use crate::noise::{hash_channel_f64, simplex_2d};
use crate::{hex_to_world, smoothstep, CellId};

/// The cell an island is seated in. Seats stand about 1.7 of it apart.
/// EMPIRICAL: an island is crossed in two to three minutes at a run.
pub const ISLAND_CELL: u32 = 320;

/// How far a seat stands off its cell's centre, in tiles along each axis,
/// so the islands show no lattice. A tile's nearest seat is its own
/// cell's or one beside it while this is small beside the cell.
const JITTER: f64 = 45.0;

/// How wide the sea lies between two islands, in tiles, before either's
/// bays.
const STRAIT: f64 = 24.0;

/// How far the world is bent before it is divided among the seats, and
/// over how many tiles each bend turns: a wide one that takes the cell
/// out of an island's outline and a narrow one for its headlands.
const BEND: [(f64, f64); 2] = [(60.0, 240.0), (18.0, 80.0)];

/// The share of cells that are open sea.
const SEA: f64 = 0.33;

/// How far each harmonic of the shore's outline draws it in at the most,
/// as a share of its reach: the bays, two to five round the island.
const SWING: [f64; 4] = [0.03, 0.035, 0.02, 0.015];

/// How far the ground rolls off the surface through the cloud, in levels
/// either way.
const ROLL: f64 = 0.8;

/// The steepest a way is laid, in levels a tile, so each stride of it is
/// a walk from the next, and how long a leg of a
/// switchback runs, in tiles.
const GRADE: f64 = 0.3;
const LEG: f64 = 50.0;

/// How far about a point no way but its own runs, in tiles: the middle of
/// its flat. How many shapes [`climb`] makes a way in.
const CORE: f64 = 6.0;
const SHAPES: usize = 14;

/// How much longer than its climb asks a way is laid, so no stride of it
/// stands at the grade itself.
const SLACK: f64 = 1.03;

/// How deep the sea floor lies off an island, and how far off its shore.
const DEPTH: f64 = 12.0;
const SHELF: f64 = 26.0;

/// How high the ground stands at the shore: clear of the sea, and no
/// more than a jump over whoever swims in it.
const STRAND: f64 = 1.6;

/// How far out toward the shore a way may turn, as a share of the way
/// there.
const INSHORE: f64 = 0.85;

/// How many points draw the shore.
const SHORE: usize = 60;

/// How far either side of its line a way is level across, in tiles.
const ROAD: f64 = 2.6;

/// How far past a way's width the land beside it runs to its height, in
/// tiles, and how many levels it runs at the most.
const SHOULDER: f64 = 4.0;

/// How many peaks and landings an island's cloud holds, each from the
/// first to short of the last, and the heights each is drawn within.
const PEAKS: [usize; 2] = [1, 4];
const LANDINGS: [usize; 2] = [10, 19];
const PEAK_HIGH: [f64; 2] = [40.0, 120.0];
const LANDING_HIGH: [f64; 2] = [2.0, 70.0];

/// How a landing's height is drawn within its range: its draw raised to
/// this, so most stand low and a few high.
const LOWLY: i32 = 2;

/// How wide a landing is drawn, in tiles: room for a den, and now and
/// then for more. One is drawn within the first two unless it is one of
/// the [`BROAD`] share, drawn within the last two.
const WIDE: [f64; 4] = [10.0, 13.0, 17.0, 23.0];
const BROAD: f64 = 0.3;

/// How far about a peak the ground stands level.
const SUMMIT: f64 = 7.0;

/// The nearest and the furthest a flat's edge lies from its point, in
/// its width.
const EDGE: [f64; 2] = [0.45, 1.15];

/// How many levels a tread stands over the next: a jump, and no more,
/// since a plateau's ledges close round hollows and a walker in one
/// must be able to leave it. How far the line between two treads
/// wanders off the ground's own contour, in treads.
const TREAD: f64 = JUMP as f64;
const WANDER: f64 = 0.9;

/// How wide a stretch of terraced or of sloped country is, in tiles, and
/// the share of the land that slopes, as the noise's value it lies under.
const COUNTRY: f64 = 150.0;
const SLOPED: f64 = -0.25;

/// How far past the edge of sloped country, in the noise's value and in
/// levels a tile of steepness alike, the treads take to come to their
/// whole height.
const MELT: f64 = 0.15;

/// The tallest tread whose edge wanders by its whole height: a taller
/// one's wanders no further. How far a plateau's edge strays in the
/// plan, in tiles. The steepest face left to slope in sloped country, in
/// levels a tile.
const SWAY: f64 = 3.0;
const STRAY: f64 = 5.0;
const WALKED: f64 = 0.6;

/// How much of the way between two plateaus' sites the face between
/// them is across, and the same in sloped country, where a face is as
/// wide as a slope; and the most tiles either is.
const BAND: f64 = 0.18;
const SLOPE: f64 = 0.7;
const WIDEST: f64 = 12.0;

/// How many slabs a face is cut toward: each stands the power of two
/// nearest that share of the face's height, none shorter than a jump nor
/// taller than [`RISER`] levels. A few tall slabs read as blocks; many
/// short ones read as rings round a hill.
const FACE: f64 = 3.0;
const RISER: f64 = 16.0;

/// The narrowest bench a face keeps between two slabs, in tiles: a face
/// too close for it stands in fewer, and sheer where it has room for none.
const LEDGE: f64 = 3.0;

/// How far a slab's top juts past its foot at the most, in tiles, and how
/// thick it is at its edge, in levels. How wide a stretch of brows is, in
/// tiles: the half of the country the noise stands over nought in.
const JUT: f64 = 6.0;
const THICK: i32 = 3;
const BROWS: f64 = 60.0;

/// How far over the land a slab or a way stands for the land to lie
/// open beneath it: a way's room and the rock of the slab.
const SPAN: f64 = APART + THICK as f64;

/// How many levels over a way the land stands, or another way runs,
/// for it to pass beneath: its headroom and the rock over that. How far
/// over its headroom the rock stands at a way's middle. How far from a
/// point a way winds round it inside the rock under it.
const APART: f64 = (HEADROOM + 2) as f64;
const ARCH: f64 = 4.0;
const WIND: f64 = 7.5;

/// How far off a way's line a place may lie and still be right under
/// or over it, in tiles.
const STACK: f64 = 1.5;

/// How far apart a way's own ground points stand along it, in tiles.
const STRIDE: f64 = 10.0;

/// How many levels apart the platforms a way climbs by stand: each
/// stride's ground is the platform nearest its height and no lower than
/// the shore, so a climb is a few broad platforms with the way sloping
/// across them.
const PLATFORM: f64 = 6.0;

/// The side of the buckets ways are found by, in tiles.
const BUCKET: f64 = 24.0;

/// How many narrow landings an island has besides its [`LANDINGS`], and
/// how many crags, fewest and most.
const NOOKS: [usize; 2] = [2, 6];
const CRAGS: [usize; 2] = [1, 3];

/// How wide a narrow landing's level ground is, and a crag across from
/// its middle to its last stone, narrowest and widest, in tiles.
const NOOK_WIDE: [f64; 2] = [8.0, 12.0];
const CRAG_WIDE: [f64; 2] = [6.0, 10.0];

/// How far into a crag every slot is rock, its core, which no one walks
/// into, and how far in its scattered edge begins: one at its middle and
/// nought at its edge.
const CRAG_CORE: f64 = 0.8;
const SCATTER: f64 = 0.08;

/// How near a peak ground lies to be a range's, and how near a river to
/// be a river's, in tiles.
const RANGE: f64 = 70.0;
const WATERSIDE: f64 = 16.0;

/// The level hard rock begins at, underfoot.
const HARD: i32 = 30;

/// The share of landings and crags whose land is wooded; how far a
/// wood spreads from its point at the least and the most, in tiles; and
/// the share of that over which it thins to nothing at its edge.
const WOODED: f64 = 0.2;
const WOOD: [f64; 2] = [35.0, 90.0];
const THINS: f64 = 0.25;

/// How much longer or shorter than itself a step is to a wood spreading,
/// at the most, by a noise that turns over so many tiles, and the
/// shortest one is: so the edge nothing stops is ragged.
const RAGGED: (f64, f64) = (1.1, 26.0);
const SPRY: f64 = 0.35;

/// The share of a tile's sites something grows at where a wood is whole,
/// and the share of what grows that is trees, the rest brush: three trees
/// to five tiles, their crowns nearly closing, and a tile in ten too full
/// to enter. How thick a wood the open ground is as good as.
const GROWN: f64 = 0.4;
const TREES: f64 = 0.5;
const OPEN: f64 = 0.025;

/// How far past its middle a trunk's roots want its tile's ground, in
/// tiles: its own width.
const ROOTS: f64 = 0.12;

/// The lowest level anything grows at, over the sand, and the levels
/// between which the trees turn from deciduous to pine.
const SOIL: i32 = 5;
const PINES: [f64; 2] = [20.0, 50.0];

/// How many springs an island has, fewest and most, how high one rises,
/// lowest and highest, in levels, and how wide the level ground about it
/// is, in tiles.
const SPRINGS: [usize; 2] = [1, 3];
const SPRING_HIGH: [f64; 2] = [12.0, 60.0];
const SPRING_WIDE: [f64; 2] = [4.0, 6.0];

/// How far under the land it runs over a river's surface lies, in levels.
const BANK: f64 = 0.3;

/// How much longer a step over level ground is to running water off the
/// lines a noise stands at nought along, at its highest and lowest, and
/// over how many tiles that noise turns. Those lines are long bending
/// curves, and a river winds as it takes the shortest way over ground so
/// stretched, along one and across to the next.
const WINDS: f64 = 9.0;
const WOUND: f64 = 26.0;

/// What a step over level ground counts as where nothing stretches it:
/// ways are told apart by whole numbers, the same on every machine. How
/// many tiles further down its course a river's run is taken to.
const STEP: f64 = 1000.0;
const AHEAD: usize = 4;

/// What a cell draws of its own, each from a channel of its hash: where
/// its seat stands, the seed its island's noises take, whether it is
/// open sea, its rock, and from each of the last three on, a bay's depth
/// and its bearing and, after the last, the draws of its cloud's points.
mod draw {
    pub const SEAT: [u64; 2] = [0, 1];
    pub const SEED: u64 = 2;
    pub const SUNK: u64 = 5;
    pub const ROCK: u64 = 7;
    pub const BAY_DEEP: u64 = 10;
    pub const BAY_BEARS: u64 = 20;
    pub const POINTS: u64 = 1000;
    /// How far the wood of each point spreads, by the point's place.
    pub const WOODS: u64 = 10_000;
    pub const BOULDERS: u64 = 0x626f_756c;
    pub const GROWTH: u64 = 0x6772_6f77;
}

/// What an island's seed is turned by for each noise of its land: the
/// roll of its ground, the edge of its flats, the country that slopes,
/// the wander of its treads, long and short, its brows, where a tread's edge
/// strays to along x and y, how a river winds, and a wood's ragged edge.
mod noise {
    pub const ROLL: u64 = 5;
    pub const EDGE: u64 = 6;
    pub const COUNTRY: u64 = 7;
    pub const WANDER: [u64; 2] = [8, 9];
    pub const BROWS: u64 = 11;
    pub const STRAY: [u64; 2] = [12, 13];
    pub const WINDS: u64 = 14;
    pub const RAGGED: u64 = 15;
}

/// What a point of the cloud is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Kind {
    /// The top of high ground.
    Peak,
    /// A place to stand, to build and to den.
    Landing,
    /// A crag: a knot of rock standing out of level ground, thinning to
    /// scattered stones at its edge.
    Crag,
    /// Where water rises: it runs from here down the land to the sea,
    /// filling what hollows it meets on the way.
    Spring,
}

/// A point of the cloud: a place in the island, in tiles from its seat,
/// its height, how far about it the ground is level, and how far a wood
/// spreads from it, nought where its land is open, in tiles.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub kind: Kind,
    pub wide: f64,
    pub wood: f64,
}

/// What an island is solved from, and all it is solved from: the cell it
/// is seated in and the tile its seat stands on, the seed its noises
/// take, its rock, its points, the peaks before the landings, and the
/// outline of its shore counted anticlockwise. The server holds an
/// island's cloud and sends it; whoever holds the cloud solves the same
/// island.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Cloud {
    pub cell: CellId,
    pub centre: (i32, i32),
    pub seed: u64,
    pub rock: Rock,
    pub points: Vec<Point>,
    pub shore: Vec<(f64, f64)>,
}

/// A place the ground runs through at a height.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Site {
    x: f64,
    y: f64,
    z: f64,
}

/// What a plateau stands about: a site, or the run of the sea's bed from
/// a site of the shore down to the floor off it.
struct Run {
    from: Site,
    to: Site,
}

/// A plateau by a place: the spot of its run the place lies nearest, the
/// height there, and how far off it is.
#[derive(Clone, Copy)]
struct Stood {
    x: f64,
    y: f64,
    z: f64,
    far: f64,
}

/// The water over a tile: the level it stands at, and the way it runs,
/// nowhere where it stands still.
#[derive(Clone, Copy)]
struct Over {
    level: i32,
    run: (f64, f64),
}

/// A tile of an island.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    /// The level it stands at: under zero is the sea's floor.
    pub level: i32,
    /// The height its ground runs through before it is rounded.
    pub surface: f64,
    /// Whether a way runs over it.
    pub road: bool,
    /// The water over it, where any lies but the sea's: the level its
    /// surface stands at, the height that surface runs through, and the
    /// way it runs, nowhere where it stands still.
    pub water: Option<(i32, f64, (f64, f64))>,
}

impl Spot {
    pub fn sea(&self) -> bool {
        self.level < 0
    }

    /// The sea's floor at the height `surface`: it lies from the first
    /// level down, as land stands from the first up, and nothing lies in
    /// the sea's own plane.
    fn bed(surface: f64) -> Self {
        Spot { level: ((surface - 1.5).round() as i32).max(-DEPTH as i32), surface, road: false, water: None }
    }

    /// Land at the height `surface`.
    fn land(surface: f64) -> Self {
        Spot { level: surface.round().max(1.0) as i32, surface, road: false, water: None }
    }

    /// A way at the height `surface`.
    fn way(surface: f64) -> Self {
        Spot { road: true, ..Self::land(surface) }
    }
}

/// A column of an island's tiles.
#[derive(Clone, Debug)]
pub struct Column {
    /// The tile open to the sky.
    pub top: Spot,
    /// The tiles under it, highest first: the land under a brow or a
    /// span, and the floors of the ways that pass beneath.
    pub under: Vec<Floor>,
}

/// A tile under another in its column.
#[derive(Clone, Copy, Debug)]
pub struct Floor {
    pub spot: Spot,
    /// The level the rock over it begins at, and the height it runs
    /// through before it is rounded.
    pub roof: i32,
    pub lid: f64,
    /// Whether it is a way's through the rock, which water ends at,
    /// and not land with the air under a brow or a span over it.
    pub bored: bool,
}

impl Column {
    /// Its tiles, highest first, as if the first had a roof no level
    /// comes to.
    fn tiles(&self) -> impl Iterator<Item = Floor> + '_ {
        std::iter::once(Floor { spot: self.top, roof: i32::MAX, lid: f64::INFINITY, bored: false }).chain(self.under.iter().copied())
    }

    /// The level water runs over its tile `k` at, counted from the top:
    /// the tile's own, in a bed, or a level over it where the rock over
    /// the next beneath is too thin for one.
    fn runs_at(&self, k: usize) -> i32 {
        let level = if k == 0 { self.top.level } else { self.under[k - 1].spot.level };
        level + i32::from(self.under[k..].iter().any(|floor| floor.roof >= level - 1))
    }
}

/// A tile of an island by its column and its place in it, counted from
/// the top.
type Place = (i32, i32, usize);

/// What water finds of a tile: the level it runs over it at, the level
/// the rock over it begins at, whether it is a way's ground, and whether
/// that way is bored through the rock ([`Floor::bored`]).
#[derive(Clone, Copy)]
struct Lies {
    level: i32,
    roof: i32,
    way: bool,
    bored: bool,
}

/// A seat beside an island's own: where it stands from the island's, in
/// tiles.
#[derive(Clone, Copy, Debug)]
struct Near {
    x: f64,
    y: f64,
}

fn drawn(cell: CellId, seed: u64, channel: u64) -> f64 {
    hash_channel_f64(cell.0 as i64, cell.1 as i64, seed ^ 0x6973_6c65, channel)
}

/// Where a place of the world lies for dividing it among the seats: off
/// its own place by a wander that is the same for every island, so the
/// line between two islands bends as one line and no island's outline is
/// its cell's.
fn bent(x: f64, y: f64, seed: u64) -> (f64, f64) {
    let wander = |k: u64| BEND.iter().enumerate().map(|(i, (far, wide))| far * simplex_2d(x / wide + 31.7 * k as f64, y / wide - 17.3 * k as f64, seed ^ 0x6265_6e64 ^ (2 * i as u64 + k))).sum::<f64>();
    (x + wander(0), y + wander(1))
}

/// The tile a cell's seat stands on.
fn seat(lattice: &HexLattice, cell: CellId, seed: u64) -> (i32, i32) {
    let (cq, cr) = lattice.cell_center(cell);
    (cq + ((2.0 * drawn(cell, seed, draw::SEAT[0]) - 1.0) * JITTER) as i32, cr + ((2.0 * drawn(cell, seed, draw::SEAT[1]) - 1.0) * JITTER) as i32)
}

/// Whether a cell is open sea.
fn sunk(cell: CellId, seed: u64) -> bool {
    drawn(cell, seed, draw::SUNK) < SEA
}

/// Ground resolved through sites: what its plateaus stand about, and
/// those a place in each bucket of it may lie near.
struct Ground {
    runs: Vec<Run>,
    buckets: HashMap<(i32, i32), Vec<u32>>,
}

/// How wide a bucket of the ground's plateaus is, in tiles.
const PLOT: f64 = 8.0;

impl Ground {
    /// The ground through `sites`, the first `shore` pairs of them the
    /// shore and the sea's floor off it by turns.
    fn through(sites: &[Site], shore: usize) -> Self {
        let bed = sites[..2 * shore].chunks(2).map(|pair| Run { from: pair[0], to: pair[1] });
        let runs: Vec<Run> = bed.chain(sites[2 * shore..].iter().map(|&site| Run { from: site, to: site })).collect();
        let ends = || runs.iter().flat_map(|run| [run.from, run.to]);
        let span = |of: fn(&Site) -> f64| {
            let (low, high) = ends().map(|site| of(&site)).fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), at| (low.min(at), high.max(at)));
            ((low - WIDEST) / PLOT).floor() as i32..=((high + WIDEST) / PLOT).floor() as i32
        };
        // A place in a bucket lies within half across it of its centre,
        // and reads no plateau three faces further off than its nearest.
        let reach = PLOT * std::f64::consts::SQRT_2 + 3.0 * WIDEST;
        let mut buckets = HashMap::new();
        for bx in span(|site| site.x) {
            for by in span(|site| site.y) {
                let centre = ((bx as f64 + 0.5) * PLOT, (by as f64 + 0.5) * PLOT);
                let far: Vec<f64> = runs.iter().map(|run| run.by(centre.0, centre.1).far).collect();
                let nearest = far.iter().copied().fold(f64::INFINITY, f64::min);
                buckets.insert((bx, by), (0..runs.len() as u32).filter(|&k| far[k as usize] <= nearest + reach).collect());
            }
        }
        Ground { runs, buckets }
    }

    /// The plateaus by a place, nearest first: every one whose face the
    /// place may be on, or that may stand between it and one. None past the cloud's last site, where the sea's
    /// floor lies level.
    fn by(&self, x: f64, y: f64) -> Vec<Stood> {
        let Some(found) = self.buckets.get(&((x / PLOT).floor() as i32, (y / PLOT).floor() as i32)) else { return Vec::new() };
        let mut by: Vec<Stood> = found.iter().map(|&k| self.runs[k as usize].by(x, y)).collect();
        let reach = by.iter().map(|stood| stood.far).fold(f64::INFINITY, f64::min) + 3.0 * WIDEST;
        by.retain(|stood| stood.far <= reach);
        by.sort_by(|a, b| a.far.total_cmp(&b.far));
        by
    }

    /// The height of the ground through the cloud at a place, its faces
    /// run smooth from foot to brow.
    fn at(&self, x: f64, y: f64) -> f64 {
        stands(&self.by(x, y), 0.0, |height| height, |brow, foot| Face::between(brow, foot, 1.0).come(0.0))
    }
}

impl Run {
    /// The plateau of this run by a place.
    fn by(&self, x: f64, y: f64) -> Stood {
        let (dx, dy) = (self.to.x - self.from.x, self.to.y - self.from.y);
        let along = (((x - self.from.x) * dx + (y - self.from.y) * dy) / (dx * dx + dy * dy).max(1e-12)).clamp(0.0, 1.0);
        let (sx, sy) = (self.from.x + dx * along, self.from.y + dy * along);
        Stood { x: sx, y: sy, z: self.from.z + (self.to.z - self.from.z) * along, far: (x - sx).span(y - sy) }
    }
}

/// The face between two plateaus: how far across it is from edge to
/// edge, in tiles, the most slabs' ledges it has the room for, how far
/// it is cut into slabs, nought a slope and one a face, and how far up
/// it from the line midway between the two a place lies, in tiles.
struct Face {
    across: f64,
    room: f64,
    cut: f64,
    up: f64,
}

impl Face {
    /// The face from the plateau at its `brow` down to the one at its
    /// `foot`, in country `risen` from sloped, nought, to stepped, one.
    /// It is as wide as a slope where the country slopes and that slope
    /// is walked, and close everywhere else: never so wide that either
    /// plateau is lost at its own site.
    fn between(brow: &Stood, foot: &Stood, risen: f64) -> Self {
        let apart = (brow.x - foot.x).span(brow.y - foot.y).max(1e-9);
        let (close, most) = ((BAND * apart).min(WIDEST), (SLOPE * apart).min(WIDEST));
        let cut = risen.max(((brow.z - foot.z) / most - WALKED) / MELT + 1.0).clamp(0.0, 1.0);
        Face { across: close + (most - close) * (1.0 - cut), room: (close / LEDGE).floor().max(1.0), cut, up: up(brow, foot, apart) }
    }

    /// The slabs a face falling `fall` levels stands in.
    fn slabs(&self, fall: f64) -> f64 {
        // The power of two nearest that share of the fall, as near is
        // counted between powers: by how many times, not by how much.
        let share = fall / FACE;
        let riser = [2.0, 4.0, 8.0, 16.0].into_iter().find(|riser| share < riser * std::f64::consts::SQRT_2).unwrap_or(RISER);
        (fall / riser.clamp(JUMP as f64, RISER)).round().clamp(1.0, self.room)
    }

    /// How far up the face a place has come, nought at its foot and one
    /// at its brow, the face run smooth and its edges `out` tiles
    /// further down it.
    fn come(&self, out: f64) -> f64 {
        (0.5 + (self.up + out) / self.across).clamp(0.0, 1.0)
    }
}

/// How far a place lies up the face from `foot` to `brow`, which stand
/// `apart`, from the line midway between the two, in tiles.
fn up(brow: &Stood, foot: &Stood, apart: f64) -> f64 {
    (foot.far * foot.far - brow.far * brow.far) / (2.0 * apart)
}

/// The height a place stands at among the plateaus `by` it, each at the
/// `height` given for its own. `share` is how far the place has come up
/// the face from a lower plateau to a higher, nought at its foot and one
/// at its brow, its edges no more than `out` tiles further down it than
/// they lie. Each plateau stands at its height and down its face
/// toward every lower one, and the ground is the highest standing at the
/// place: so plateaus of one height are one, and where three meet the
/// ground is one height whichever the place is nearest. The sea's floor
/// where there is none.
fn stands(by: &[Stood], out: f64, height: impl Fn(f64) -> f64, share: impl Fn(&Stood, &Stood) -> f64) -> f64 {
    let mut ground = f64::NEG_INFINITY;
    for brow in by {
        let top = height(brow.z);
        let mut stood = top;
        for foot in by.iter().filter(|foot| foot.z < brow.z) {
            if stood <= ground {
                break;
            }
            // No face is wider than this: past it the nearer has all.
            let apart = (brow.x - foot.x).span(brow.y - foot.y).max(1e-9);
            let up = up(brow, foot, apart);
            let come = if 2.0 * (up.abs() - out) >= WIDEST.min(SLOPE * apart) { f64::from(up > 0.0) } else { share(brow, foot) };
            let low = height(foot.z);
            stood = stood.min(low + come * (top - low));
        }
        ground = ground.max(stood);
    }
    if ground.is_finite() { ground } else { -DEPTH }
}

/// The land at a place among the plateaus `by` it, standing in `treads`:
/// its plateau, standing in low ledges that wander, or as it rolls in
/// sloped country. A face stands in slabs of one height from the ledge at
/// its foot to the ledge at its brow, so it meets both; in sloped country
/// it is as wide as a slope and is left to slope where that is walked.
/// Every slab's edge stands `out` tiles further down its face than it
/// lies.
fn terraced(by: &[Stood], treads: &Treads, out: f64) -> f64 {
    // How far up each face the place has come.
    let share = |brow: &Stood, foot: &Stood| {
        let face = Face::between(brow, foot, treads.risen);
        let level = face.come(0.0);
        if face.cut == 0.0 || treads.tread(brow.z) - treads.tread(foot.z) < JUMP as f64 {
            return level;
        }
        let slabs = face.slabs(brow.z - foot.z);
        level + face.cut * ((slabs * face.come(face.cut * out)).round() / slabs - level)
    };
    stands(by, out, |height| treads.tread(height), share).max(1.0)
}

/// How the land stands in ledges at a place: how far the country there
/// has risen from sloped, nought, to stepped, one, how far its ledges'
/// edges wander, and how far the ground rolls.
struct Treads {
    risen: f64,
    wander: f64,
    roll: f64,
}

impl Treads {
    /// The height the land stands at whose plateau is at `height`.
    fn tread(&self, height: f64) -> f64 {
        let stepped = TREAD * ((height + self.roll + self.wander * TREAD.min(SWAY)) / TREAD).round();
        height + self.roll + self.risen * (stepped - height - self.roll)
    }
}

/// One island: its cloud, solved.
pub struct Island {
    /// The tile its seat stands on.
    pub centre: (i32, i32),
    /// The cell it is seated in.
    pub cell: CellId,
    seed: u64,
    pub cloud: Cloud,
    /// The ways the solver laid, each a chain of places and heights.
    pub ways: Vec<Vec<(f64, f64, f64)>>,
    rock: Rock,
    ground: Ground,
    /// The legs of its ways over the ground and of those under it, by
    /// the buckets they reach.
    lanes: HashMap<(i32, i32), Vec<[Site; 2]>>,
    burrows: HashMap<(i32, i32), Vec<[Site; 2]>>,
    /// The water over its tiles, by the tile.
    water: HashMap<Place, Over>,
    /// The level of each tile of a way that comes down to a ford.
    fords: HashMap<Place, i32>,
    /// How thick a wood stands over its tiles ([`Island::wooded`]), found
    /// when what grows there is first asked: an island drawn from afar is
    /// asked for its ground alone.
    woods: OnceLock<HashMap<(i32, i32), f64>>,
}

impl Cloud {
    /// The cloud of `cell` on `lattice` under the world's `seed`, every
    /// part of it drawn from the two; none where the cell is open sea.
    pub fn drawn(lattice: &HexLattice, cell: CellId, seed: u64) -> Option<Self> {
        if sunk(cell, seed) {
            return None;
        }
        let centre = seat(lattice, cell, seed);
        let near: Vec<Near> = lattice
            .neighbor_cells(cell)
            .into_iter()
            .map(|beside| {
                let other = seat(lattice, beside, seed);
                let (x, y) = hex_to_world(other.0 - centre.0, other.1 - centre.1);
                Near { x, y }
            })
            .collect();
        let h = |channel: u64| drawn(cell, seed, channel);
        let (ox, oy) = hex_to_world(centre.0, centre.1);
        let bent = |x: f64, y: f64| {
            let (bx, by) = bent(ox + x, oy + y, seed);
            (bx - ox, by - oy)
        };
        let rock = if h(draw::ROCK) < 0.5 { Rock::Sandstone } else { Rock::Limestone };
        let (points, shore) = compose(&h, &near, &bent);
        Some(Cloud { cell, centre, seed: (h(draw::SEED) * u64::MAX as f64) as u64, rock, points, shore })
    }

    /// The tile a place of the island, from its centre, lies on.
    pub fn tile_at(&self, x: f64, y: f64) -> (i32, i32) {
        let (ox, oy) = hex_to_world(self.centre.0, self.centre.1);
        crate::world_to_hex(ox + x, oy + y)
    }

    /// Its landings, in the order they were drawn: the tile at the middle
    /// of each, and how wide its level ground is, in tiles.
    pub fn landings(&self) -> impl Iterator<Item = ((i32, i32), f64)> + '_ {
        self.points.iter().filter(|p| p.kind == Kind::Landing).map(|p| (self.tile_at(p.x, p.y), p.wide))
    }
}

impl Island {
    /// The island of `cell` on `lattice` under the world's `seed`, as its
    /// cloud is drawn; none where the cell is open sea.
    pub fn of(lattice: &HexLattice, cell: CellId, seed: u64) -> Option<Self> {
        Cloud::drawn(lattice, cell, seed).map(Self::solve)
    }

    /// The ground and the ways through `cloud`.
    pub fn solve(cloud: Cloud) -> Self {
        let (centre, cell, seed, rock) = (cloud.centre, cloud.cell, cloud.seed, cloud.rock);
        // The shore, a walk up from the sea, the floor off it, and the
        // points.
        let count = cloud.shore.len();
        let mut sites = Vec::new();
        for (k, &(x, y)) in cloud.shore.iter().enumerate() {
            let (before, after) = (cloud.shore[(k + count - 1) % count], cloud.shore[(k + 1) % count]);
            let (ox, oy) = (after.1 - before.1, before.0 - after.0);
            let far = ox.span(oy).max(1e-9);
            sites.push(Site { x, y, z: STRAND });
            sites.push(Site { x: x + SHELF * ox / far, y: y + SHELF * oy / far, z: -DEPTH });
        }
        sites.extend(cloud.points.iter().map(|p| Site { x: p.x, y: p.y, z: p.z }));
        // The ground through the shore and the points alone, which a way
        // runs over or under.
        let bare = Ground::through(&sites, count);
        // The points whose plateaus meet, as the triangles through the
        // sites join them: no two sites share a place and no four a
        // circle, each moved by a part of a tile its own count gives.
        let places: Vec<(f64, f64)> = sites.iter().enumerate().map(|(i, s)| (s.x + 0.37 * (i as f64 * 0.618).fract(), s.y + 0.37 * (i as f64 * 0.414).fract())).collect();
        let joined = triangulate(&places);
        let mut sides = std::collections::HashSet::new();
        for corners in joined {
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                if let (Some(i), Some(j)) = (corners[a].checked_sub(2 * count), corners[b].checked_sub(2 * count)) {
                    sides.extend([(i, j), (j, i)]);
                }
            }
        }

        // The tree of ways through the points and down to the shore that
        // asks the least way made.
        let spot = |p: &Point| (p.x, p.y, p.z);
        // A way turns well inside the shore: the ground past it is the
        // sea's.
        let kept = |(x, y): (f64, f64)| {
            let shore = (0..count).filter_map(|k| {
                let (a, b) = (cloud.shore[k], cloud.shore[(k + 1) % count]);
                let across = x * (b.1 - a.1) - y * (b.0 - a.0);
                let (out, along) = ((a.0 * (b.1 - a.1) - a.1 * (b.0 - a.0)) / across, (a.0 * y - a.1 * x) / across);
                (across.abs() > 1e-9 && out > 0.0 && (0.0..=1.0).contains(&along)).then_some(out)
            });
            let most = INSHORE * shore.fold(f64::INFINITY, f64::min);
            if most < 1.0 { (x * most, y * most) } else { (x, y) }
        };
        // Whether the land stands a roof and more over a place at a
        // height, so a way there runs under it.
        let deep = |(x, y, z): (f64, f64, f64)| bare.at(x, y) - z > APART;
        // How long the way between two places must be.
        let asks = |a: (f64, f64, f64), b: (f64, f64, f64)| (a.0 - b.0).span(a.1 - b.1).max((a.2 - b.2).abs() / GRADE);
        // And between two points. Two the triangles
        // do not join are joined straight and under the land, most of
        // the way, or after every other.
        let apart = |&(i, j): &(usize, usize)| {
            let (a, b) = (spot(&cloud.points[i]), spot(&cloud.points[j]));
            if sides.contains(&(i, j)) {
                return asks(a, b);
            }
            let (far, need) = ((a.0 - b.0).span(a.1 - b.1), (a.2 - b.2).abs() / GRADE);
            let through = strides(&[a, b]);
            let under = through.iter().filter(|&&stride| deep(stride)).count();
            if SLACK * need <= far && 2 * under > through.len() { far } else { 1e6 + asks(a, b) }
        };
        // Each way is the first of `joins`, those asking the least way
        // made before the rest, that is long enough for its climb and runs
        // clear of every way laid before it and of every point but its own
        // ends: none where no way does, and a way is never laid through
        // another.
        type At = (f64, f64, f64);
        let lay = |lines: &[Vec<At>], mut joins: Vec<(f64, At, At)>| {
            joins.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (_, a, b) in joins {
                for shape in 0..SHAPES + 2 {
                    let way = if shape < SHAPES { climb(a, b, shape, kept) } else { wound(a, b, shape % 2 == 0, kept) };
                    if GRADE * long(&way.iter().copied().map(flat).collect::<Vec<_>>()) >= (b.2 - a.2).abs() && clear(&way, lines, &cloud.points) {
                        return Some(way);
                    }
                }
            }
            None
        };
        // The tree grown from one point: its ways, the points on it and the
        // places along its ways. To each point not yet on it, from a point
        // that is or from anywhere along a way.
        let grown = |root: usize| {
            let (mut lines, mut on, mut joints) = (Vec::new(), vec![root], Vec::<At>::new());
            loop {
                let mut joins: Vec<(f64, At, At)> = Vec::new();
                for i in (0..cloud.points.len()).filter(|i| !on.contains(i)) {
                    let to = spot(&cloud.points[i]);
                    joins.extend(on.iter().map(|&j| (apart(&(i, j)), spot(&cloud.points[j]), to)));
                    joins.extend(joints.iter().map(|&from| (asks(from, to), from, to)));
                }
                let Some(line) = lay(&lines, joins) else { break (lines, on, joints) };
                on.extend(line.last().and_then(|end| cloud.points.iter().position(|p| spot(p) == *end)));
                let way = strides(&line);
                joints.extend(&way[1..way.len() - 1]);
                lines.push(line);
            }
        };
        // A way may wall off a point none comes to yet. The tree is grown
        // again from that point, whose way is then laid with nothing in
        // its room, and the one that comes to the most points stands.
        let (mut lines, mut on, mut joints, mut roots) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        while let Some(root) = (0..cloud.points.len()).find(|i| !on.contains(i) && !roots.contains(i)) {
            roots.push(root);
            let tree = grown(root);
            if tree.1.len() >= on.len() {
                (lines, on, joints) = tree;
            }
        }
        // And from anywhere on it one more way, to the shore.
        let from = on.iter().map(|&i| spot(&cloud.points[i])).chain(joints);
        let shore = lay(&lines, from.flat_map(|from| cloud.shore.iter().map(move |&(x, y)| (x, y, STRAND)).map(move |to| (asks(from, to), from, to))).collect());
        lines.extend(shore);
        let ways: Vec<Vec<At>> = lines.iter().map(|line| strides(line)).collect();

        // A stride runs under the land where the land stands a roof and
        // more over it, or another way passes that far over it, right
        // above it or across the leg it ends: it is no ground then, and
        // the land is resolved without it. Every other stride is the
        // way's own ground.
        let legs: Vec<(usize, usize, [At; 2])> = ways.iter().enumerate().flat_map(|(w, way)| way.windows(2).enumerate().map(move |(k, leg)| (w, k, [leg[0], leg[1]]))).collect();
        let covered = |w: usize, k: usize, (x, y, z): At| {
            legs.iter().filter(|&&(v, j, _)| v != w || (j != k && j + 1 != k)).any(|&(_, _, [a, b])| {
                let (far, height) = beside_leg((x, y), a, b);
                far <= STACK && height - z >= APART
            })
        };
        let crossed = |w: usize, k: usize| {
            let [a, b] = [ways[w][k], ways[w][k + 1]];
            legs.iter().filter(|&&(v, j, _)| v != w || j.abs_diff(k) > 1).any(|&(_, _, [c, d])| {
                crossing(flat(a), flat(b), flat(c), flat(d)).is_some_and(|(t, u)| (c.2 + (d.2 - c.2) * u) - (a.2 + (b.2 - a.2) * t) >= APART)
            })
        };
        let passed: Vec<Vec<bool>> = ways.iter().enumerate().map(|(w, way)| {
            let under_one = |k: usize| k + 1 < way.len() && crossed(w, k);
            way.iter().enumerate().map(|(k, &stride)| covered(w, k, stride) || under_one(k) || (k > 0 && under_one(k - 1))).collect()
        }).collect();
        // The land is resolved through the strides that are ground, and
        // which are ground is read off the land: a stride first taken
        // to lie under the bare land is ground after all where the land
        // through the ways stands no roof over it. Strides only ever
        // come up, so this ends.
        let mut sunk: Vec<Vec<bool>> = ways.iter().zip(&passed).map(|(way, passed)| way.iter().zip(passed).map(|(&stride, &passed)| passed || deep(stride)).collect()).collect();
        // A stride the land lies a span's height under is no ground
        // either: the way stands over the land there as a span of rock
        // with the air under it. It comes down to be ground the same way.
        let mut aloft: Vec<Vec<bool>> = ways.iter().map(|way| way.iter().map(|&(x, y, z)| z - bare.at(x, y) >= SPAN).collect()).collect();
        let ground = loop {
            let mut through = sites.clone();
            for ((way, sunk), aloft) in ways.iter().zip(&sunk).zip(&aloft) {
                let made = way.iter().zip(sunk.iter().zip(aloft)).skip(1).take(way.len() - 2).filter(|(_, (sunk, aloft))| !**sunk && !**aloft);
                through.extend(made.map(|(&(x, y, z), _)| Site { x, y, z: (PLATFORM * (z / PLATFORM).round()).max(STRAND) }));
            }
            let ground = Ground::through(&through, count);
            let mut risen = false;
            for (w, way) in ways.iter().enumerate() {
                for (k, &(x, y, z)) in way.iter().enumerate() {
                    if sunk[w][k] && !passed[w][k] && ground.at(x, y) - z <= APART {
                        sunk[w][k] = false;
                        risen = true;
                    }
                    if aloft[w][k] && z - ground.at(x, y) < SPAN {
                        aloft[w][k] = false;
                        risen = true;
                    }
                }
            }
            if !risen {
                break ground;
            }
        };
        let (mut over, mut under) = (Vec::new(), Vec::new());
        for (way, sunk) in ways.iter().zip(&sunk) {
            for (k, leg) in way.windows(2).enumerate() {
                let leg = [leg[0], leg[1]].map(|(x, y, z)| Site { x, y, z });
                if sunk[k] || sunk[k + 1] { under.push(leg) } else { over.push(leg) }
            }
        }

        let mut island = Island { centre, cell, seed, cloud, ways, rock, ground, lanes: bucketed(over), burrows: bucketed(under), water: HashMap::new(), fords: HashMap::new(), woods: OnceLock::new() };
        island.water = island.flooded();
        island.fords = island.forded();
        island
    }

    fn local(&self, q: i32, r: i32) -> (f64, f64) {
        hex_to_world(q - self.centre.0, r - self.centre.1)
    }

    /// The ways of `legs` a place lies within `reach` of, nearest first:
    /// how far off each one's line it lies, and the height the way has
    /// reached beside it. Of the legs of one way running on from each
    /// other, which hold a place at one height, the nearest speaks.
    fn beside(legs: &HashMap<(i32, i32), Vec<[Site; 2]>>, (x, y): (f64, f64), reach: f64) -> Vec<(f64, f64)> {
        let Some(legs) = legs.get(&(bucket(x), bucket(y))) else { return Vec::new() };
        let mut held: Vec<(f64, f64)> = legs
            .iter()
            .map(|&[a, b]| beside_leg((x, y), (a.x, a.y, a.z), (b.x, b.y, b.z)))
            .filter(|&(far, _)| far <= reach)
            .collect();
        held.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut kept: Vec<(f64, f64)> = Vec::new();
        for (far, height) in held {
            if kept.iter().all(|&(_, other)| (other - height).abs() >= APART) {
                kept.push((far, height));
            }
        }
        kept
    }

    /// The height a point's flat holds a place at, where one does: the
    /// nearest point's, as far as it is wide. The flat lies level at the
    /// point's height whatever plateau a way's stride would stand there,
    /// and stops where another point is nearer: past one it would be a
    /// hole in the ground about it.
    fn flat(&self, (x, y): (f64, f64)) -> Option<f64> {
        let (far, p) = self.cloud.points.iter().map(|p| ((p.x - x).span(p.y - y), p)).min_by(|a, b| a.0.total_cmp(&b.0))?;
        // Its edge wanders in and out of its width by which way from the
        // point it lies, and never by how far: a piece of a flat apart
        // from it is a hole in the ground it lies in.
        let out = p.wide / far.max(1e-9);
        let wander = simplex_2d((p.x + (x - p.x) * out) / 9.0, (p.y + (y - p.y) * out) / 9.0, self.seed ^ noise::EDGE);
        let edge = (EDGE[0] + EDGE[1]) / 2.0 + (EDGE[1] - EDGE[0]) / 2.0 * wander;
        (far <= p.wide * edge).then_some(p.z)
    }

    /// How far the ground rolls off its resolved height at a place.
    fn roll(&self, (x, y): (f64, f64)) -> f64 {
        ROLL * simplex_2d(x / 24.0, y / 24.0, self.seed ^ noise::ROLL)
    }

    /// The land at a place, apart from the ways, a point's flat or the
    /// ground's tread, and the slab that stands open over it, where one
    /// does. Where the sea lies there, the height of its floor.
    ///
    /// Slabs stand in stretches of brows and off every point's flat:
    /// the land the place would lie on were every face's edge a few
    /// tiles further out. So the slabs are the land itself, moved: whole
    /// along every edge, each level with the land behind it. One too low
    /// over the land for it to lie open beneath is rock down to it, and
    /// the land stands as high, under a higher slab too: land that left
    /// the low ones out would be a slot behind them.
    fn land(&self, (x, y): (f64, f64)) -> Result<(f64, Option<f64>), f64> {
        let roll = self.roll((x, y));
        let surface = self.ground.at(x, y) + roll;
        if surface < 0.5 {
            return Err(surface);
        }
        if let Some(flat) = self.flat((x, y)) {
            return Ok((flat, None));
        }
        // A plateau's outline strays in the plan: the ground is read
        // whole at the place strayed to.
        let stray = |k: u64| STRAY * simplex_2d(x / 34.0, y / 34.0, self.seed ^ k);
        let by = self.ground.by(x + stray(noise::STRAY[0]), y + stray(noise::STRAY[1]));
        let treads = self.treads((x, y), roll);
        let stood = |out: f64| terraced(&by, &treads, out);
        let mut land = stood(0.0);
        // A slab juts no further than half as far as the place lies off
        // a flat, so its reach changes by less than a tile from one tile
        // to the next and every tile of it joins the slab behind it.
        let off = self.cloud.points.iter().map(|p| (p.x - x).span(p.y - y) - p.wide * EDGE[1]).fold(f64::INFINITY, f64::min);
        let jut = (JUT * simplex_2d(x / BROWS, y / BROWS, self.seed ^ noise::BROWS)).min(off / 2.0);
        let slab = if jut > 0.0 { stood(jut) } else { land };
        if slab <= land {
            return Ok((land, None));
        }
        // Slab by slab, the lowest first: a bench is wider than a tile,
        // so a tile further out at a time passes none by.
        for out in 1..=jut.ceil() as i32 {
            let next = stood(jut.min(out.into()));
            if next.round() - land.round() >= SPAN {
                return Ok((land, Some(slab)));
            }
            land = land.max(next);
        }
        Ok((land, None))
    }

    /// How the land at a place, the ground there rolling by `roll`,
    /// stands in ledges.
    fn treads(&self, (x, y): (f64, f64), roll: f64) -> Treads {
        // Sloped country comes on over a margin, its ledges' risers
        // shrinking into it and its faces widening.
        let country = simplex_2d(x / COUNTRY, y / COUNTRY, self.seed ^ noise::COUNTRY);
        let wander = WANDER * (simplex_2d(x / 45.0, y / 45.0, self.seed ^ noise::WANDER[0]) + 0.2 * simplex_2d(x / 12.0, y / 12.0, self.seed ^ noise::WANDER[1]));
        Treads { risen: ((country - SLOPED) / MELT).clamp(0.0, 1.0), wander, roll }
    }

    /// The water of the island, risen at each spring of its cloud and
    /// poured over its dry tiles, under a roof as in the open: lowest
    /// ground first, and over level ground by the shortest way, winding,
    /// until it comes to the sea, to the mouth of a way under ground or to
    /// the course of a spring before. It crosses a way, and goes down one,
    /// or its shoulder, only once it has found no other ground so low: a
    /// way is often the gentlest descent there is, and would be a river's
    /// bed from end to end.
    ///
    /// The water over a tile flooded so stood as high as the highest
    /// ground flooded after it, which it had to rise over to go on. Its
    /// course is the way out: where the water stood no higher than the
    /// ground there it is a river, over the course and the tiles beside it
    /// at that height, and where it stood higher, a lake as high as its
    /// brim. A hollow the course does not come to is dry, though the flood
    /// went over it. Where a river falls to dry ground beside its course,
    /// over the same lip, the water there runs on as a spring's does. So
    /// water never lies in a cut, none stands but where a river feeds it
    /// and runs on, and none falls but to water.
    ///
    /// The mouth of a way under ground is as much a way out as the sea:
    /// water that finds no open ground so low goes in there and is gone,
    /// and a lake stands no higher than the mouth's floor. One that stood
    /// over it would shut the way, often the only one there is.
    fn flooded(&self) -> HashMap<Place, Over> {
        // What each tile is to water, read a column at a time.
        let columns: RefCell<HashMap<(i32, i32), Vec<Lies>>> = RefCell::default();
        let lies = |(q, r, k): Place| -> Option<Lies> {
            let mut columns = columns.borrow_mut();
            let column = columns.entry((q, r)).or_insert_with(|| {
                let ways = Self::beside(&self.lanes, self.local(q, r), ROAD + SHOULDER);
                let dry = self.dry(q, r);
                let way = |spot: Spot| spot.road || ways.iter().any(|&(_, height)| (height - spot.surface).abs() < SPAN);
                dry.tiles().enumerate().map(|(k, Floor { spot, roof, bored, .. })| Lies { level: dry.runs_at(k), roof, way: way(spot), bored }).collect()
            });
            column.get(k).copied()
        };
        let ground = |place: Place| lies(place).expect("a tile of its column");
        // The tiles beside one with air open between the two, and those
        // of them water goes on to.
        let open = |place: Place| {
            let here = ground(place);
            let columns = DIRECTIONS.map(|(dq, dr)| (place.0 + dq, place.1 + dr));
            let tiles = columns.into_iter().flat_map(|(q, r)| (0..).map(move |k| (q, r, k)).map_while(|side| Some((side, lies(side)?))));
            tiles.filter(|(_, there)| here.level.max(there.level) < here.roof.min(there.roof)).collect::<Vec<(Place, Lies)>>()
        };
        let beside = |place: Place| open(place).into_iter().filter(|(_, there)| !there.bored).map(|(side, _)| side).collect::<Vec<Place>>();
        let mut water: HashMap<Place, Over> = HashMap::new();
        let mut courses = HashSet::new();
        // Where water comes to the ground: at each spring, and then
        // wherever a river falls to ground its own course does not take.
        let springs = self.cloud.points.iter().filter(|p| p.kind == Kind::Spring);
        let mut sources: VecDeque<Place> = springs.map(|spring| self.cloud.tile_at(spring.x, spring.y)).map(|(q, r)| (q, r, 0)).collect();
        while let Some(source) = sources.pop_front() {
            if water.contains_key(&source) {
                continue;
            }
            // The tiles the water may go on to, each with how high it
            // stands to do so, whether that is down a way or in at a mouth,
            // how far it has come and the tile it comes from; and those it
            // has gone over, in order. The tiles themselves settle two
            // alike, so the flood is one flood on every machine.
            let mut ahead = BinaryHeap::from([Reverse((ground(source).level, false, 0, source, source))]);
            let mut from = HashMap::new();
            let mut over = Vec::new();
            let mut end = source;
            while let Some(Reverse((high, _, far, tile, before))) = ahead.pop() {
                if from.contains_key(&tile) {
                    continue;
                }
                from.insert(tile, before);
                end = tile;
                let Lies { level, bored, .. } = ground(tile);
                if level < 0 || bored || courses.contains(&tile) {
                    break;
                }
                over.push((tile, level, high));
                for (next, there) in open(tile).into_iter().filter(|(next, _)| !from.contains_key(next)) {
                    let (x, y) = self.local(next.0, next.1);
                    let step = 1.0 + WINDS * simplex_2d(x / WOUND, y / WOUND, self.seed ^ noise::WINDS).abs();
                    let down = there.way && there.level < level && !there.bored;
                    let high = if down { level } else { there.level };
                    ahead.push(Reverse((high, down || there.bored, far + (STEP * step) as i64, next, tile)));
                }
            }
            // The way out, from the end back up to the source.
            let mut course = vec![end];
            let mut last = end;
            while from[&last] != last {
                last = from[&last];
                course.push(last);
            }
            // How high the water stood over each tile as it went on.
            let mut high = water.get(&end).map_or(0, |over| over.level);
            let mut stood = HashMap::new();
            for (tile, level, on) in over.into_iter().rev() {
                high = high.max(level);
                stood.insert(tile, high);
                high = high.max(on);
            }
            let mut wet = Vec::new();
            for k in 1..course.len() {
                let (tile, on) = (course[k], course[k.saturating_sub(AHEAD)]);
                let level = stood[&tile];
                let run = if ground(tile).level < level { (0.0, 0.0) } else { hex_to_world(on.0 - tile.0, on.1 - tile.1) };
                water.insert(tile, Over { level, run });
                wet.push(tile);
            }
            // The tiles beside it that hold its water: none lower beside
            // them but what is wet or fills. From the end up, so what a
            // river falls to is wet before what it falls from is asked.
            for &tile in &course[1..] {
                let over = water[&tile];
                for side in beside(tile) {
                    let held = |tile: Place| {
                        let lies = ground(tile).level;
                        lies >= over.level || water.contains_key(&tile) || stood.get(&tile).is_some_and(|&high| high > lies)
                    };
                    if over.run != (0.0, 0.0) && !water.contains_key(&side) && beside(side).into_iter().all(held) && ground(side).level == over.level {
                        water.insert(side, over);
                        wet.push(side);
                    }
                }
            }
            // Out from the river over the hollows it comes to.
            while let Some(tile) = wet.pop() {
                for side in beside(tile) {
                    let Some(&level) = stood.get(&side).filter(|&&level| ground(side).level < level) else { continue };
                    if !water.contains_key(&side) {
                        water.insert(side, Over { level, run: (0.0, 0.0) });
                        wet.push(side);
                    }
                }
            }
            for &tile in &course[1..] {
                let over = water[&tile];
                let falls = |side: &Place| {
                    let lies = self.dry(side.0, side.1).tiles().nth(side.2).expect("a tile of its column").spot.level;
                    lies < over.level && !walked(lies, over.level) && !water.contains_key(side)
                };
                sources.extend(beside(tile).into_iter().filter(falls));
            }
            courses.extend(course);
        }
        water
    }

    /// The tiles of the ways that come down to their fords, and the level
    /// each stands at. A river's bed is cut through a way it crosses, and
    /// where the way climbs from the water the cut and the climb are more
    /// than a walk: the way steps down to the bed a level a tile, from as
    /// far up as it stands over that.
    fn forded(&self) -> HashMap<Place, i32> {
        let mut fords = HashMap::new();
        let dry = |(q, r, k): Place| self.dry(q, r).tiles().nth(k).expect("a tile of its column").spot;
        let mut come: Vec<(Place, i32)> = self.water.keys().map(|&place| (place, dry(place))).map(|(place, dry)| (place, self.wet(place, dry).level, dry.level)).filter(|&(_, bed, level)| bed < level).map(|(place, bed, _)| (place, bed)).collect();
        while let Some((place, level)) = come.pop() {
            let here = dry(place);
            if !here.road {
                continue;
            }
            for (q, r) in DIRECTIONS.map(|(dq, dr)| (place.0 + dq, place.1 + dr)) {
                for (k, Floor { spot: way, .. }) in self.dry(q, r).tiles().enumerate() {
                    let side = (q, r, k);
                    let stands = fords.get(&side).copied().unwrap_or(way.level);
                    if way.road && !self.water.contains_key(&side) && walked(here.level, way.level) && stands > level + 1 {
                        fords.insert(side, level + 1);
                        come.push((side, level + 1));
                    }
                }
            }
        }
        fords
    }

    /// The tile `dry` at `place` as it lies under its water. A river lies
    /// in a bed a level deep, its surface a little under the land it runs
    /// over, a way it crosses too, which comes down to it; a lake, or a
    /// river over rock too thin for a bed, stands over its ground as that
    /// is. At the shore's own level the sea comes up a river's bed.
    fn wet(&self, place: Place, dry: Spot) -> Spot {
        let Some(&Over { level, run }) = self.water.get(&place) else {
            return match self.fords.get(&place) {
                Some(&level) => Spot { level, surface: level as f64, ..dry },
                None => dry,
            };
        };
        if dry.level < level {
            return Spot { water: Some((level, level as f64, run)), ..dry };
        }
        if level <= 1 {
            return Spot { level: -1, surface: -1.0, road: false, ..dry };
        }
        Spot { level: level - 1, surface: dry.surface.min(level as f64) - 1.0, road: false, water: Some((level, level as f64 - BANK, run)) }
    }

    /// The column at (q, r), its water over its tiles. Where water leaves
    /// a swimmer no headroom under a roof the rock comes down to the
    /// ground and no tile lies there.
    pub fn at(&self, q: i32, r: i32) -> Column {
        let dry = self.dry(q, r);
        let under = dry.under.iter().zip(1..).map(|(&floor, k)| Floor { spot: self.wet((q, r, k), floor.spot), ..floor });
        let under = under.filter(|floor| floor.spot.water.is_none_or(|(level, ..)| floor.roof - (level - 1) >= HEADROOM)).collect();
        Column { top: self.wet((q, r, 0), dry.top), under }
    }

    /// The column at (q, r) with no water over it: its ground, a way's
    /// where one runs over it, and under it the land beneath a brow or a
    /// span and the floors of the ways that pass there, each with its
    /// headroom and more beneath what stands over it, the rock over it
    /// arched from the way's sides to its middle and never thinner than a
    /// level. Where the land stands less than a headroom over the highest
    /// such way, or under it, that way is open to the sky and its floor is
    /// the ground; a way too near under another has no floor of its own
    /// there.
    fn dry(&self, q: i32, r: i32) -> Column {
        self.lies(self.local(q, r))
    }

    /// The column at a place, any place, as [`Island::dry`] has it at a
    /// tile's middle.
    fn lies(&self, (x, y): (f64, f64)) -> Column {
        let near = Self::beside(&self.lanes, (x, y), ROAD + SHOULDER);
        let (land, slab) = match self.land((x, y)) {
            Ok((land, slab)) => (Ok(land), slab),
            Err(floor) => (Err(floor), None),
        };
        let mut top = match (near.first().filter(|way| way.0 <= ROAD), land) {
            (Some(&(_, height)), _) => Spot::way(height),
            // Beside a way the land runs to the way's height as a
            // shoulder: the whole way where that is a slope to walk, and
            // less the further it stands off it, to nothing where the way
            // is a span over it. A shoulder that ended at one height
            // would wall in the tiles it left.
            (None, Ok(height)) => Spot::land(near.first().map_or(height, |&(far, way)| {
                let off = height - way;
                let run = off.clamp(-SHOULDER, SHOULDER) * ((SPAN - off.abs()) / (SPAN - SHOULDER)).clamp(0.0, 1.0);
                height - run * (1.0 - (far - ROAD) / SHOULDER)
            })),
            (None, Err(floor)) => return Column { top: Spot::bed(floor), under: Vec::new() },
        };
        let mut under: Vec<Floor> = Vec::new();
        // A way that stands a span's height over the land, or over the
        // sea, is a span of rock with the land or the sea's floor beneath
        // it: one solid to the sea would dam the bay it crosses.
        if top.road {
            let land = land.map_or_else(Spot::bed, Spot::land);
            if (top.level - land.level.max(0)) as f64 >= SPAN {
                under.push(Floor { spot: land, roof: top.level - THICK, lid: top.surface - THICK as f64, bored: false });
            }
        }
        // Under a brow the ground is the slab's, and what stood here lies
        // beneath it with the slab's foot for its roof.
        if let Some(slab) = slab.map(Spot::land).filter(|slab| under.is_empty() && (slab.level - top.level) as f64 >= SPAN) {
            under.push(Floor { spot: top, roof: slab.level - THICK, lid: slab.surface - THICK as f64, bored: false });
            top = slab;
        }
        let mut floors = Self::beside(&self.burrows, (x, y), ROAD);
        floors.sort_by(|a, b| b.1.total_cmp(&a.1));
        let mut over = under.last().map_or(top, |land| land.spot);
        let jutting = !under.is_empty();
        for (k, (off, floor)) in floors.into_iter().enumerate() {
            let floor = Spot::way(floor);
            if over.level - floor.level > HEADROOM {
                let arch = ARCH * (1.0 - (off / ROAD) * (off / ROAD));
                let roof = (floor.level + HEADROOM + arch.round() as i32).min(over.level - 1);
                let lid = (floor.surface + HEADROOM as f64 + arch).min(over.surface - 1.0);
                under.push(Floor { spot: floor, roof, lid, bored: true });
                over = floor;
            } else if k == 0 && jutting {
                // Open to the air under the brow: the way is the ground
                // there.
                under[0].spot = floor;
                over = floor;
            } else if k == 0 && !top.road {
                top = floor;
                over = floor;
            }
        }
        Column { top, under }
    }

    /// Where the corner three tiles share stands off their hexagons'
    /// ([`Bend`]), as the first of them has it: on the line of the cliff
    /// that goes by it, as far as a corner slides. `tiles` go in turn
    /// round it and stand at `level`. The line is where the dry land
    /// comes past the middle of the face, from the tile the cliff parts
    /// from the others to the nearer in height of those.
    pub fn bend(&self, tiles: [(i32, i32); 3], level: [i32; 3]) -> Bend {
        let Some(of) = parted(level) else { return Bend::default() };
        let [(x, y), a, b] = [of, (of + 1) % 3, (of + 2) % 3].map(|k| self.local(tiles[k].0, tiles[k].1));
        let [own, one, other] = [of, (of + 1) % 3, (of + 2) % 3].map(|k| self.dry(tiles[k].0, tiles[k].1).top.surface);
        let next = if (one - own).abs() <= (other - own).abs() { one } else { other };
        // From its middle to where the three meet, a radius off.
        let out = ((a.0 + b.0 - 2.0 * x) / 3.0, (a.1 + b.1 - 2.0 * y) / 3.0);
        let owns = |by: i32| {
            let far = 1.0 + by as f64 * Bend::MOST as f64 / Bend::STEPS as f64;
            let stands = self.lies((x + out.0 * far, y + out.1 * far)).top.surface;
            (stands - own).abs() < (stands - next).abs()
        };
        // The last step at which the land is still that tile's.
        let (mut held, mut past) = (-Bend::STEPS - 1, Bend::STEPS + 1);
        while past - held > 1 {
            let mid = (held + past) / 2;
            if owns(mid) { held = mid } else { past = mid }
        }
        Bend::slid(of, held.max(-Bend::STEPS))
    }

    /// The rock at the surface of ground at `level`: soft by the shore,
    /// the island's own over most of it, and the hard rock under it all
    /// on its heights.
    pub fn rock_at(&self, level: i32) -> Rock {
        match level {
            ..8 => Rock::Shale,
            8..30 => self.rock,
            _ => Rock::Basement,
        }
    }

    /// How thick a wood stands over each tile a wood comes to, whole at
    /// one. It spreads from each point whose land is wooded, step by step
    /// over the open ground to the lowest cost, no further than the point
    /// was drawn, up or down a ledge and no cliff, and into no water nor
    /// down to the sand.
    fn wooded(&self) -> HashMap<(i32, i32), f64> {
        let mut woods: HashMap<(i32, i32), f64> = HashMap::new();
        // The level of each tile come to, none where nothing grows.
        let mut soil: HashMap<(i32, i32), Option<i32>> = HashMap::new();
        for point in self.cloud.points.iter().filter(|p| p.wood > 0.0) {
            let reach = STEP * point.wood;
            let source = self.cloud.tile_at(point.x, point.y);
            let mut ahead = BinaryHeap::from([Reverse((0, source, self.at(source.0, source.1).top.level))]);
            let mut seen = HashSet::new();
            while let Some(Reverse((far, tile, level))) = ahead.pop() {
                if !seen.insert(tile) {
                    continue;
                }
                let thick = woods.entry(tile).or_insert(0.0);
                *thick = thick.max(((1.0 - far as f64 / reach) / THINS).min(1.0));
                for side in DIRECTIONS.map(|(dq, dr)| (tile.0 + dq, tile.1 + dr)).into_iter().filter(|side| !seen.contains(side)) {
                    let (x, y) = self.local(side.0, side.1);
                    let step = (1.0 + RAGGED.0 * simplex_2d(x / RAGGED.1, y / RAGGED.1, self.seed ^ noise::RAGGED)).max(SPRY);
                    let far = far + (STEP * step) as i64;
                    if far as f64 >= reach {
                        continue;
                    }
                    let grows = || Some(self.at(side.0, side.1).top).filter(|top| top.water.is_none() && top.level >= SOIL).map(|top| top.level);
                    if let Some(up) = soil.entry(side).or_insert_with(grows).filter(|up| (up - level).abs() <= JUMP as i32) {
                        ahead.push(Reverse((far, side, up)));
                    }
                }
            }
        }
        woods
    }

    /// What stands in the slots of the tile at (q, r), which is `spot`:
    /// a crag's boulders, every slot at its core and thinning to none at
    /// its edge, and the trees and brush of the wood over it, or of open
    /// ground, at the sites the boulders leave, each by its own hash. A
    /// way is kept clear, water holds nothing, and nothing grows on a
    /// flat or on the sand, nor a tree where the land it would root in is
    /// past a cliff from its tile's.
    pub fn cover_at(&self, q: i32, r: i32, spot: &Spot) -> Cover {
        if spot.road || spot.sea() || spot.water.is_some() {
            return Cover::NONE;
        }
        let (x, y) = self.local(q, r);
        let crags = self.cloud.points.iter().filter(|p| p.kind == Kind::Crag);
        let near = crags.map(|p| 1.0 - (p.x - x).span(p.y - y) / p.wide).fold(0.0, f64::max);
        let share = smoothstep((near - SCATTER) / (CRAG_CORE - SCATTER));
        let slots = (0..TILE_SLOTS as usize).filter(|&k| hash_channel_f64(q as i64, r as i64, self.seed ^ draw::BOULDERS, k as u64) < share);
        let cover = slots.fold(Cover::NONE, |cover, k| cover.with_boulder(k));
        let cover = if cover.is_empty() { cover } else { cover.with_rock(self.rock_at(spot.level)) };
        if spot.level < SOIL || self.flat((x, y)).is_some() {
            return cover;
        }
        let thick = self.woods.get_or_init(|| self.wooded()).get(&(q, r)).map_or(OPEN, |thick| thick.max(OPEN));
        let pines = (spot.level as f64 - PINES[0]) / (PINES[1] - PINES[0]);
        (0..SITES.len()).fold(cover, |cover, k| {
            let draw = |of: u64| hash_channel_f64(q as i64, r as i64, self.seed ^ draw::GROWTH, 3 * k as u64 + of);
            let growth = if draw(0) >= GROWN * thick {
                return cover;
            } else if draw(1) >= TREES {
                Content::Brush
            } else if draw(2) < pines {
                Content::Pine
            } else {
                Content::Deciduous
            };
            let rooted = || {
                // Toward the neighbour the site faces, a tile off, and across.
                let (nx, ny) = self.local(q + SITES[k].0, r + SITES[k].1);
                let (sway, (ux, uy)) = (common::sway(q, r, k), (nx - x, ny - y));
                let along = common::SLOT_SHARE + sway.along + ROOTS;
                let place = (x + ux * along - uy * sway.across, y + uy * along + ux * sway.across);
                walked(self.lies(place).top.level, spot.level)
            };
            if cover.has_room(k, growth) && (growth == Content::Brush || rooted()) { cover.with(k, growth) } else { cover }
        })
    }

    /// What the ground at a tile is to what might den there: a river's
    /// where one runs near, or the hard rock of the heights, or a range's
    /// where a peak stands near, or open land.
    pub fn habitat(&self, q: i32, r: i32) -> Habitat {
        let (x, y) = self.local(q, r);
        let mut peaks = self.cloud.points.iter().filter(|p| p.kind == Kind::Peak);
        let waterside = self.water.iter().any(|(&(q, r, _), over)| {
            let (wx, wy) = self.local(q, r);
            over.run != (0.0, 0.0) && (wx - x).span(wy - y) <= WATERSIDE
        });
        if waterside {
            Habitat::River
        } else if self.at(q, r).top.level >= HARD {
            Habitat::Rock
        } else if peaks.any(|p| (p.x - x).span(p.y - y) <= RANGE) {
            Habitat::Range
        } else {
            Habitat::Open
        }
    }
}

/// Legs by the buckets they reach, each as far to either side as a way
/// and its shoulder lie.
fn bucketed(legs: Vec<[Site; 2]>) -> HashMap<(i32, i32), Vec<[Site; 2]>> {
    let mut found: HashMap<(i32, i32), Vec<[Site; 2]>> = HashMap::new();
    for [a, b] in legs {
        for bx in bucket(a.x.min(b.x) - ROAD - SHOULDER)..=bucket(a.x.max(b.x) + ROAD + SHOULDER) {
            for by in bucket(a.y.min(b.y) - ROAD - SHOULDER)..=bucket(a.y.max(b.y) + ROAD + SHOULDER) {
                found.entry((bx, by)).or_default().push([a, b]);
            }
        }
    }
    found
}

/// The seat of `cell` on `lattice` under the world's `seed`, in the
/// world, and whether it is open sea: what divides the world's tiles
/// among its islands.
pub fn seat_of(lattice: &HexLattice, cell: CellId, seed: u64) -> ((f64, f64), bool) {
    let at = seat(lattice, cell, seed);
    (hex_to_world(at.0, at.1), sunk(cell, seed))
}

/// Where a tile lies for dividing the world among the seats ([`seat_of`]):
/// it is the ground of the seat nearest this place.
pub fn bent_tile(q: i32, r: i32, seed: u64) -> (f64, f64) {
    let (x, y) = hex_to_world(q, r);
    bent(x, y, seed)
}

/// How deep the sea's floor lies past every island, in levels.
pub const SEA_FLOOR: f64 = -DEPTH;

/// The line of a way from `a` to `b`, each a place and a height, no
/// steeper than [`GRADE`]: straight where they stand far enough apart for
/// their heights, else in legs that swing to either side of the line
/// between them by turns, as far as makes the way long enough. A turn
/// stands no further out than `kept` lets it, and a way that cannot be
/// made long enough inside that comes back short. Each `shape` under
/// [`SHAPES`] is another such way: swung first to the other side, or in
/// more legs.
fn climb(a: (f64, f64, f64), b: (f64, f64, f64), shape: usize, kept: impl Fn((f64, f64)) -> (f64, f64)) -> Vec<(f64, f64, f64)> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let far = dx.span(dy).max(1e-9);
    let need = SLACK * (b.2 - a.2).abs() / GRADE;
    if need <= far {
        return vec![a, b];
    }
    let legs = ((need / LEG).ceil() as usize).max(2) + shape / 2;
    let turned = |swing: f64| -> Vec<(f64, f64)> {
        (0..=legs)
            .map(|k| {
                let side = if k == 0 || k == legs { 0.0 } else if k % 2 == 1 { swing } else { -swing };
                let along = k as f64 / legs as f64;
                let turn = (a.0 + dx * along - dy / far * side, a.1 + dy * along + dx / far * side);
                if side == 0.0 { turn } else { kept(turn) }
            })
            .collect()
    };
    let mut swing = (need / legs as f64) / 4.0 * if shape % 2 == 0 { 1.0 } else { -1.0 };
    let mut turns = turned(swing);
    for _ in 0..40 {
        if long(&turns) >= need {
            break;
        }
        swing *= 1.1;
        turns = turned(swing);
    }
    let whole = long(&turns);
    let mut gone = 0.0;
    let mut way = vec![a];
    for leg in turns.windows(2) {
        gone += (leg[1].0 - leg[0].0).span(leg[1].1 - leg[0].1);
        way.push((leg[1].0, leg[1].1, a.2 + (b.2 - a.2) * gone / whole));
    }
    // It ends on `b` to the bit, whatever the sums came to.
    way.pop();
    way.push(b);
    way
}

/// The line of a way from `a` to `b` that winds inside the rock under
/// the higher of them: straight from the lower toward the higher for as
/// much of the climb as that length takes, then round the higher at
/// [`WIND`] from it, `left` about or right, a sixth of the way round to
/// a leg, each lap passing over the last, and in to it from the last
/// leg. No steeper than [`GRADE`].
fn wound(a: (f64, f64, f64), b: (f64, f64, f64), left: bool, kept: impl Fn((f64, f64)) -> (f64, f64)) -> Vec<(f64, f64, f64)> {
    let (low, high) = if a.2 <= b.2 { (a, b) } else { (b, a) };
    let (dx, dy) = (low.0 - high.0, low.1 - high.1);
    let far = dx.span(dy);
    if far < 2.0 * WIND {
        return vec![a, b];
    }
    let rise = high.2 - low.2;
    let straight = rise.min(GRADE * (far - WIND) / SLACK);
    let legs = ((SLACK * (rise - straight) / GRADE - WIND) / WIND).ceil().max(0.0) as usize;
    let toward = dy.angle(dx);
    let round = (0..=legs).map(|k| {
        let turn = toward + (if left { 1.0 } else { -1.0 }) * k as f64 * PI / 3.0;
        kept((high.0 + WIND * turn.cosine(), high.1 + WIND * turn.sine()))
    });
    let mut way: Vec<(f64, f64, f64)> = std::iter::once((low.0, low.1, low.2)).chain(round.map(|(x, y)| (x, y, 0.0))).chain([high]).collect();
    // The climb left is spread along the winding by its length.
    let lengths: Vec<f64> = way.windows(2).map(|leg| (leg[1].0 - leg[0].0).span(leg[1].1 - leg[0].1)).collect();
    let whole: f64 = lengths[1..].iter().sum();
    let mut gone = 0.0;
    for k in 1..way.len() - 1 {
        way[k].2 = low.2 + straight + (rise - straight) * gone / whole.max(1e-9);
        gone += lengths[k];
    }
    if a.2 > b.2 {
        way.reverse();
    }
    way
}

/// How far a place lies off the leg from `a` to `b`, and how far along
/// the leg, none to whole, the nearest place of it lies.
fn off_leg(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let along = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy).max(1e-12)).clamp(0.0, 1.0);
    ((p.0 - a.0 - along * dx).span(p.1 - a.1 - along * dy), along)
}

/// Which side of the line from `a` through `b` a place lies on, by its
/// sign.
fn side(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0)
}

/// Where the leg from `a` to `b` crosses the leg from `c` to `d`, as how
/// far along each, none where they do not cross.
fn crossing(a: (f64, f64), b: (f64, f64), c: (f64, f64), d: (f64, f64)) -> Option<(f64, f64)> {
    let (over, across, here, there) = (side(c, a, b), side(d, a, b), side(a, c, d), side(b, c, d));
    (over * across < 0.0 && here * there < 0.0).then(|| (here / (here - there), over / (over - across)))
}

/// How long a line is on the ground, in tiles.
fn long(line: &[(f64, f64)]) -> f64 {
    line.windows(2).map(|leg| (leg[1].0 - leg[0].0).span(leg[1].1 - leg[0].1)).sum()
}

/// The bucket a place lies in along one axis.
fn bucket(at: f64) -> i32 {
    (at / BUCKET).floor() as i32
}

/// A place and its height without the height.
fn flat((x, y, _): (f64, f64, f64)) -> (f64, f64) {
    (x, y)
}

/// How far a place lies off the leg from `a` to `b`, each a place and a
/// height, and how high the leg stands beside it.
fn beside_leg(p: (f64, f64), a: (f64, f64, f64), b: (f64, f64, f64)) -> (f64, f64) {
    let (far, along) = off_leg(p, flat(a), flat(b));
    (far, a.2 + (b.2 - a.2) * along)
}

/// A way's line in strides: every turn of it, and between two turns the
/// places no more than [`STRIDE`] apart, each at the height the line has
/// reached there.
fn strides(line: &[(f64, f64, f64)]) -> Vec<(f64, f64, f64)> {
    let mut way = Vec::from_iter(line.first().copied());
    for leg in line.windows(2) {
        let (a, b) = (leg[0], leg[1]);
        let steps = ((b.0 - a.0).span(b.1 - a.1) / STRIDE).ceil().max(1.0) as usize;
        way.extend((1..steps).map(|k| k as f64 / steps as f64).map(|t| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t)));
        way.push(b);
    }
    way
}

/// Whether `way` runs clear of every way of `laid` and every one of
/// `points` but those at its ends: no leg of it within two ways' width of
/// a leg it shares no end with, another way's or its own, none leaving a
/// place close beside another way's leg from there or along it, and none
/// over the middle of a point's flat but the leg that ends there, but where the one passes
/// well over the other ([`APART`]). Two points stand as near as
/// they were drawn: a way to one comes no nearer another, or a way to
/// another, than the two points are.
fn clear(way: &[(f64, f64, f64)], laid: &[Vec<(f64, f64, f64)>], points: &[Point]) -> bool {
    let room = 2.0 * ROAD + 1.0;
    let beside = |p: (f64, f64), leg: &[(f64, f64, f64)]| beside_leg(p, leg[0], leg[1]);
    let apart = |one: &[(f64, f64, f64)], other: &[(f64, f64, f64)]| {
        let (a, b, c, d) = (flat(one[0]), flat(one[1]), flat(other[0]), flat(other[1]));
        // Two legs from one place part by their room in two strides.
        for (at, to, toward) in [(a, b, c), (a, b, d), (b, a, c), (b, a, d)] {
            if at == toward {
                let other = if toward == c { d } else { c };
                let out = |end: (f64, f64)| {
                    let far = (end.0 - at.0).span(end.1 - at.1).max(1e-9);
                    ((end.0 - at.0) / far, (end.1 - at.1) / far)
                };
                let (u, v) = (out(to), out(other));
                return 2.0 * STRIDE * (u.0 - v.0).span(u.1 - v.1) > room;
            }
        }
        // A leg may leave from along another, well across it.
        if off_leg(a, c, d).0 < 1e-6 {
            let (far, long) = ((b.0 - a.0).span(b.1 - a.1), (d.0 - c.0).span(d.1 - c.1));
            return (side(b, c, d) / (far * long).max(1e-9)).abs() > 0.4;
        }
        // Legs to two points keep the room the points leave them.
        let pointed = |end: &(f64, f64)| points.iter().any(|p| (p.x, p.y) == *end);
        let between = [a, b].iter().filter(|e| pointed(e)).flat_map(|e| [c, d].into_iter().filter(|f| pointed(f)).map(|f| (e.0 - f.0).span(e.1 - f.1))).fold(f64::INFINITY, f64::min);
        let room = room.min(0.9 * between);
        // Where two legs cross, one passes over the other or they meet.
        if let Some((t, u)) = crossing(a, b, c, d) {
            return ((one[0].2 + (one[1].2 - one[0].2) * t) - (other[0].2 + (other[1].2 - other[0].2) * u)).abs() >= APART;
        }
        // Else they come nearest at an end of one: each end keeps its
        // room from the other leg, or stands right over or under it. Two
        // ways side by side nearer than their room are in each other's
        // width whatever their heights.
        let ends = [(one[0], other), (one[1], other), (other[0], one), (other[1], one)];
        ends.iter().all(|&(end, leg)| {
            let (far, height) = beside(flat(end), leg);
            far > room || (far <= STACK && (height - end.2).abs() >= APART)
        })
    };
    let own = way.windows(2).enumerate().all(|(k, leg)| way.windows(2).skip(k + 2).all(|other| apart(leg, other)));
    let ends = [way.first(), way.last()].map(|end| end.map(|&p| flat(p)));
    // A point at an end of the way is come to by one leg, and the rest
    // keep off its middle as they do off any other's.
    let keep = |p: &Point| ends.iter().flatten().map(|end| (end.0 - p.x).span(end.1 - p.y)).filter(|far| *far > 0.0).map(|far| 0.9 * far).fold(CORE + ROAD, f64::min);
    // A way keeps off a point's flat, or passes well under it.
    let flats = points.iter().all(|p| {
        way.windows(2).filter(|leg| leg.iter().all(|&end| flat(end) != (p.x, p.y))).all(|leg| {
            let (far, height) = beside((p.x, p.y), leg);
            far > keep(p) || p.z - height >= APART
        })
    });
    let free = way.windows(2).all(|leg| laid.iter().flat_map(|other| other.windows(2)).all(|other| apart(leg, other)));
    own && flats && free
}

/// The triangles through `places`, no place inside the circle through
/// another three: every place joined to those nearest it, the same for
/// the same places in the same order.
fn triangulate(places: &[(f64, f64)]) -> Vec<[usize; 3]> {
    let count = places.len();
    // Three places round all the rest, which the first triangle joins and
    // no triangle kept does.
    let far = 64.0 * ISLAND_CELL as f64;
    let all: Vec<(f64, f64)> = places.iter().copied().chain([(-far, -far), (far, -far), (0.0, far)]).collect();
    let turned = |[a, b, c]: [usize; 3]| (all[b].0 - all[a].0) * (all[c].1 - all[a].1) - (all[b].1 - all[a].1) * (all[c].0 - all[a].0);
    let holds = |t: [usize; 3], p: (f64, f64)| {
        let [a, b, c] = t.map(|i| (all[i].0 - p.0, all[i].1 - p.1));
        let (la, lb, lc) = (a.0 * a.0 + a.1 * a.1, b.0 * b.0 + b.1 * b.1, c.0 * c.0 + c.1 * c.1);
        a.0 * (b.1 * lc - lb * c.1) - a.1 * (b.0 * lc - lb * c.0) + la * (b.0 * c.1 - b.1 * c.0) > 0.0
    };
    let mut triangles = vec![[count, count + 1, count + 2]];
    for (i, &place) in places.iter().enumerate() {
        let (inside, kept): (Vec<_>, Vec<_>) = triangles.into_iter().partition(|&t| holds(t, place));
        triangles = kept;
        // The hole's rim: each edge of one triangle taken out and no other.
        let edges: Vec<(usize, usize)> = inside.iter().flat_map(|&[a, b, c]| [(a, b), (b, c), (c, a)]).collect();
        for &(a, b) in &edges {
            if !edges.contains(&(b, a)) {
                let made = [a, b, i];
                triangles.push(if turned(made) > 0.0 { made } else { [b, a, i] });
            }
        }
    }
    triangles.retain(|t| t.iter().all(|&i| i < count));
    triangles
}

/// An island's cloud, drawn from `h`, a number from none to one for each
/// channel, among the seats `near` it, with `bent` giving where a place
/// lies for dividing the world: its outline, and its points, each drawn
/// alone anywhere inside the outline at any height its kind has.
fn compose(h: &impl Fn(u64) -> f64, near: &[Near], bent: &impl Fn(f64, f64) -> (f64, f64)) -> (Vec<Point>, Vec<(f64, f64)>) {
    let bays = [0, 1, 2, 3].map(|k| (SWING[k] * (0.4 + 0.6 * h(draw::BAY_DEEP + k as u64)), 2.0 * PI * h(draw::BAY_BEARS + k as u64)));
    // How far inside the line midway to the nearest seat a place lies.
    let inside = |x: f64, y: f64| {
        let (x, y) = bent(x, y);
        near.iter().map(|n| n.x.span(n.y) / 2.0 - (x * n.x + y * n.y) / n.x.span(n.y)).fold(f64::INFINITY, f64::min)
    };
    // How far out the island's own ground first ends that way: half a
    // strait short of the line, found by steps and then halved down.
    let edge = |angle: f64| {
        let land = |out: f64| inside(out * angle.cosine(), out * angle.sine()) > STRAIT / 2.0;
        let Some(past) = (1..).map(|k| k as f64 * 4.0).find(|&out| !land(out) || out > 2.0 * ISLAND_CELL as f64) else { return 0.0 };
        let (mut low, mut high) = (past - 4.0, past);
        for _ in 0..8 {
            let mid = (low + high) / 2.0;
            if land(mid) { low = mid } else { high = mid }
        }
        low
    };
    let reach = |angle: f64| edge(angle) * (1.0 - bays.iter().enumerate().map(|(k, (swing, phase))| swing * (0.5 + 0.5 * ((k + 2) as f64 * angle + phase).cosine())).sum::<f64>());
    let mut channel = draw::POINTS;
    let mut draw = || {
        channel += 1;
        h(channel)
    };
    let within = |low: f64, high: f64, share: f64| low + (high - low) * share;
    let point = |x: f64, y: f64, z: f64, kind: Kind, wide: f64| Point { x, y, z, kind, wide, wood: 0.0 };

    let shore = (0..SHORE)
        .map(|k| {
            let angle = 2.0 * PI * k as f64 / SHORE as f64;
            (reach(angle) * angle.cosine(), reach(angle) * angle.sine())
        })
        .collect();
    let peaks = within(PEAKS[0] as f64, PEAKS[1] as f64, draw()) as usize;
    let landings = within(LANDINGS[0] as f64, LANDINGS[1] as f64, draw()) as usize;
    let points = (0..peaks + landings)
        .map(|k| {
            // Anywhere inside the shore, as likely in one place as another.
            let (angle, out) = (2.0 * PI * draw(), draw().sqrt());
            let (x, y) = (0.92 * out * reach(angle) * angle.cosine(), 0.92 * out * reach(angle) * angle.sine());
            let (high, broad, wide) = (draw(), draw(), draw());
            if k < peaks {
                point(x, y, within(PEAK_HIGH[0], PEAK_HIGH[1], high), Kind::Peak, SUMMIT)
            } else {
                let wide = if broad < BROAD { within(WIDE[2], WIDE[3], wide) } else { within(WIDE[0], WIDE[1], wide) };
                point(x, y, within(LANDING_HIGH[0], LANDING_HIGH[1], lowly(high)), Kind::Landing, wide)
            }
        })
        .collect::<Vec<Point>>();
    // The narrow landings and the crags are drawn after every peak and
    // landing, so those stand where they would with none.
    let nooks = within(NOOKS[0] as f64, (NOOKS[1] + 1) as f64, draw()) as usize;
    let crags = within(CRAGS[0] as f64, (CRAGS[1] + 1) as f64, draw()) as usize;
    let more = (0..nooks + crags).map(|k| {
        let (angle, out) = (2.0 * PI * draw(), draw().sqrt());
        let (x, y) = (0.92 * out * reach(angle) * angle.cosine(), 0.92 * out * reach(angle) * angle.sine());
        let (z, wide) = (within(LANDING_HIGH[0], LANDING_HIGH[1], lowly(draw())), draw());
        if k < nooks {
            point(x, y, z, Kind::Landing, within(NOOK_WIDE[0], NOOK_WIDE[1], wide))
        } else {
            point(x, y, z, Kind::Crag, within(CRAG_WIDE[0], CRAG_WIDE[1], wide))
        }
    });
    let mut points: Vec<Point> = points.into_iter().chain(more.collect::<Vec<_>>()).collect();
    // And the springs after those.
    let springs = within(SPRINGS[0] as f64, (SPRINGS[1] + 1) as f64, draw()) as usize;
    for _ in 0..springs {
        let (angle, out) = (2.0 * PI * draw(), draw().sqrt());
        let (x, y) = (0.92 * out * reach(angle) * angle.cosine(), 0.92 * out * reach(angle) * angle.sine());
        points.push(point(x, y, within(SPRING_HIGH[0], SPRING_HIGH[1], draw()), Kind::Spring, within(SPRING_WIDE[0], SPRING_WIDE[1], draw())));
    }
    for (k, point) in points.iter_mut().enumerate().filter(|(_, p)| !matches!(p.kind, Kind::Peak | Kind::Spring)) {
        let share = h(draw::WOODS + k as u64) / WOODED;
        if share < 1.0 {
            point.wood = within(WOOD[0], WOOD[1], share);
        }
    }
    (points, shore)
}

/// A share of the way up the landings' heights, skewed low: the share
/// raised to [`LOWLY`].
fn lowly(share: f64) -> f64 {
    (0..LOWLY).fold(1.0, |raised, _| raised * share)
}

/// The six ways from a tile to the tiles beside it.
pub const DIRECTIONS: [(i32, i32); 6] = [(1, 0), (0, 1), (-1, 1), (-1, 0), (0, -1), (1, -1)];

/// How far from its seat an island's tiles are read, in tiles: past its
/// furthest shore.
#[cfg(test)]
pub(crate) const REACH: i32 = 430;

#[cfg(test)]
mod tests {
    use super::*;

    const S: u64 = 0x9E3779B97F4A7C15;
    /// On the last two a way walls a point off, grown from the first, and
    /// a river comes to the mouth of a way in a hollow with no other way
    /// out so low.
    const CELLS: [CellId; 10] = [(0, 0), (1, 0), (-3, 2), (7, -5), (12, 9), (-8, -8), (4, 4), (-2, 6), (34, 6), (33, 13)];

    fn islands() -> impl Iterator<Item = Island> {
        let lattice = HexLattice::new(ISLAND_CELL);
        CELLS.into_iter().filter_map(move |cell| Island::of(&lattice, cell, S))
    }

    /// Every land tile reached from the ground at `from` at a walk up and
    /// any drop down, over the tiles `at` gives, each its place and its
    /// level: a column's ground, and the floors of the ways under it,
    /// each stepped to from under the rock over it.
    fn walked(at: impl Fn(i32, i32) -> Column, from: (i32, i32)) -> HashSet<(i32, i32, i32)> {
        let tiles = |q: i32, r: i32| at(q, r).tiles().filter(|floor| !floor.spot.sea()).map(|floor| (floor.spot.level, floor.roof)).collect::<Vec<_>>();
        let start = (from.0, from.1, at(from.0, from.1).top.level);
        let mut seen = HashSet::from([start]);
        let mut queue = VecDeque::from([start]);
        while let Some((q, r, here)) = queue.pop_front() {
            for d in DIRECTIONS {
                for (level, roof) in tiles(q + d.0, r + d.1) {
                    if level - here <= 1 && here < roof && seen.insert((q + d.0, r + d.1, level)) {
                        queue.push_back((q + d.0, r + d.1, level));
                    }
                }
            }
        }
        seen
    }

    /// The same cell gives the same cloud, and the same cloud the same
    /// ground.
    #[test]
    fn a_cloud_solves_the_same_every_time() {
        let (Some(a), Some(b)) = (islands().next(), islands().next()) else { panic!("no island") };
        assert_eq!(a.cloud, b.cloud);
        for q in (-300..300).step_by(7) {
            for r in (-300..300).step_by(7) {
                let (here, there) = (a.at(a.centre.0 + q, a.centre.1 + r), b.at(b.centre.0 + q, b.centre.1 + r));
                assert_eq!(format!("{here:?}"), format!("{there:?}"));
            }
        }
    }

    /// A corner slid short of its furthest stands on its cliff's line:
    /// the dry land there is still at the height of the tile it is slid
    /// from, and a step on it is nearer the other side's.
    #[test]
    fn a_bent_corner_stands_on_the_line_of_its_cliff() {
        let mut on = 0;
        for island in islands().take(3) {
            for (q, r) in (-90..90).step_by(2).flat_map(|q| (-90..90).step_by(3).map(move |r| (q + 1, r))) {
                let tiles = [(0, 0), (1, 0), (1, -1)].map(|(dq, dr)| (island.centre.0 + q + dq, island.centre.1 + r + dr));
                let level = tiles.map(|(q, r)| island.at(q, r).top.level);
                let (of, by) = island.bend(tiles, level).told();
                if by == 0 || by.abs() == Bend::STEPS {
                    continue;
                }
                on += 1;
                let [own, a, b] = [0, 1, 2].map(|k| tiles[(of + k) % 3]).map(|(q, r)| (island.local(q, r), island.dry(q, r).top.surface));
                let height = |by: i32| {
                    let far = (1.0 + by as f64 * Bend::MOST as f64 / Bend::STEPS as f64) / 3.0;
                    let out = |own: f64, a: f64, b: f64| own + (a + b - 2.0 * own) * far;
                    island.lies((out(own.0.0, a.0.0, b.0.0), out(own.0.1, a.0.1, b.0.1))).top.surface
                };
                let nearer = |height: f64| (height - own.1).abs() < (height - a.1).abs().min((height - b.1).abs());
                assert!(nearer(height(by)), "the land at the corner of {tiles:?} slid {by} is not its own");
                assert!((height(by + 1) - own.1).abs() >= (height(by + 1) - a.1).abs().min((height(by + 1) - b.1).abs()), "the land past the corner of {tiles:?} slid {by} is still its own");
            }
        }
        assert!(on > 200, "{on} corners on a line");
    }

    /// Every point of an island's cloud is walked to from the sea, the
    /// highest peak as the lowest landing, where a way comes down to the
    /// shore a jump over a swimmer, and stands at its height.
    #[test]
    fn every_point_is_walked_to() {
        for island in islands() {
            let tile = |p: &Point| island.cloud.tile_at(p.x, p.y);
            let &(x, y, _) = island.ways.last().and_then(|way| way.last()).expect("a way");
            let (eq, er) = island.cloud.tile_at(x, y);
            let near = (-4..=4).flat_map(|dq: i32| ((-4).max(-4 - dq)..=4.min(4 - dq)).map(move |dr| (eq + dq, er + dr)));
            let swum = |&(q, r): &(i32, i32)| !island.at(q, r).top.sea() && island.at(q, r).top.level <= JUMP as i32 && DIRECTIONS.iter().any(|(dq, dr)| island.at(q + dq, r + dr).top.sea());
            let ashore = near.into_iter().find(swum).unwrap_or_else(|| panic!("no way out of the sea on the island at {:?}", island.centre));
            let walked = walked(|q, r| island.at(q, r), ashore);
            for p in &island.cloud.points {
                let (q, r) = tile(p);
                let stands = island.at(q, r).top;
                // Its ground, or the river that runs over it in a bed.
                assert!((stands.surface - p.z).abs().min(stands.water.map_or(f64::INFINITY, |water| (water.1 - p.z).abs())) < 1.0, "the {:?} at ({:.0}, {:.0}) on the island at {:?} stands off its height", p.kind, p.x, p.y, island.centre);
                assert!(walked.contains(&(q, r, stands.level)), "no walk to the {:?} at ({:.0}, {:.0}, {:.0}) on the island at {:?}", p.kind, p.x, p.y, p.z, island.centre);
            }
        }
    }

    /// Ways run under the land: the islands hold tiles with a floor
    /// beneath them, each with its headroom or more of air over it, or
    /// over whoever swims there, and rock over that under the ground, and
    /// where a way comes out from under, its floor is the ground.
    #[test]
    fn a_way_under_the_land_keeps_its_roof() {
        let (mut hollow, mut mouths) = (0, 0);
        for island in islands() {
            for q in (-300..300).step_by(2) {
                for r in (-300..300).step_by(2) {
                    let at = |q: i32, r: i32| island.at(island.centre.0 + q, island.centre.1 + r);
                    let here = at(q, r);
                    let mut over = here.top.level;
                    for &Floor { spot, roof, .. } in &here.under {
                        hollow += 1;
                        assert!(roof - footing(&spot) >= HEADROOM && roof < over);
                        over = spot.level;
                        mouths += DIRECTIONS.iter().map(|d| at(q + d.0, r + d.1)).filter(|out| out.under.is_empty() && out.top.road && (out.top.surface - spot.surface).abs() <= 1.0).count();
                    }
                }
            }
        }
        assert!(hollow > 0 && mouths > 0, "{hollow} tiles over a way and {mouths} of them at its mouth");
    }

    /// The land of some points is wooded and of more is open, a peak's
    /// and a spring's always. What grows stands on open ground over the
    /// sand, clear of ways, water and flats; and trees stand thicker where
    /// a wood does than in the open, where some do too.
    #[test]
    fn a_wood_stands_clear_of_ways_water_and_flats() {
        let (mut wooded, mut open) = (0, 0);
        let (mut trees, mut tiles) = ([0; 2], [0; 2]);
        for island in islands() {
            for p in &island.cloud.points {
                assert!(p.wood == 0.0 || !matches!(p.kind, Kind::Peak | Kind::Spring), "a {:?} is wooded", p.kind);
                *if p.wood > 0.0 { &mut wooded } else { &mut open } += 1;
            }
            let woods = island.wooded();
            for q in (-300..300).step_by(3) {
                for r in (-300..300).step_by(3) {
                    let (q, r) = (island.centre.0 + q, island.centre.1 + r);
                    let top = island.at(q, r).top;
                    let bare = top.road || top.water.is_some() || top.level < SOIL || island.flat(island.local(q, r)).is_some();
                    let grown = island.cover_at(q, r, &top).filled().collect::<Vec<_>>();
                    assert!(!bare || grown.is_empty(), "{grown:?} at ({q}, {r}) on {top:?}");
                    if !bare {
                        let whole = usize::from(woods.get(&(q, r)).is_some_and(|&thick| thick == 1.0));
                        tiles[whole] += 1;
                        trees[whole] += grown.iter().filter(|(_, growth)| *growth != Content::Brush).count();
                    }
                }
            }
        }
        assert!(0 < wooded && wooded < open, "{wooded} points wooded and {open} open");
        let [open, wood] = [0, 1].map(|of| trees[of] as f64 / tiles[of] as f64);
        assert!(0.0 < open && open < wood, "{open} trees to a tile in the open and {wood} in a wood");
    }

    /// The level one stands at over a tile: its ground, or afloat a level
    /// under its water, and in the sea at the sea's own.
    fn footing(spot: &Spot) -> i32 {
        if spot.sea() { 0 } else { spot.water.map_or(spot.level, |water| spot.level.max(water.0 - 1)) }
    }

    /// Every island with a spring has water, under a roof as in the open,
    /// and all of it lies over its tile. A river runs on over water that
    /// never climbs until it comes to the sea or into the mouth of a way
    /// through the rock, and falls to no other dry ground; a lake stands
    /// over no lower dry ground, and none shuts a way under ground; and
    /// whoever wades into a river gets out of it at a jump, to the
    /// island's lowest point, with no swim through the sea.
    #[test]
    fn a_spring_waters_its_island() {
        let roofed: usize = std::thread::scope(|scope| {
            let watered = islands().filter(|island| island.cloud.points.iter().any(|p| p.kind == Kind::Spring)).map(|island| scope.spawn(move || watered(&island))).collect::<Vec<_>>();
            watered.into_iter().map(|island| island.join().expect("watered")).sum()
        });
        assert!(roofed > 0, "no water runs under a roof");
    }

    /// Holds the water of `island` to what
    /// [`a_spring_waters_its_island`] says of it, and gives how many of
    /// its tiles lie under a roof.
    fn watered(island: &Island) -> usize {
        let mut columns: HashMap<(i32, i32), Vec<Floor>> = HashMap::new();
        for q in -REACH..=REACH {
            for r in (-REACH).max(-REACH - q)..=REACH.min(REACH - q) {
                let (q, r) = (island.centre.0 + q, island.centre.1 + r);
                columns.insert((q, r), island.at(q, r).tiles().collect());
            }
        }
        // The tiles beside one with air open between the two.
        let beside = |(q, r, k): Place| {
            let here = columns[&(q, r)][k];
            let columns = DIRECTIONS.into_iter().filter_map(|(dq, dr)| columns.get_key_value(&(q + dq, r + dr)));
            let tiles = columns.flat_map(|(&(q, r), tiles)| tiles.iter().enumerate().map(move |(k, &there)| ((q, r, k), there)));
            tiles.filter(|(_, there)| here.spot.level.max(there.spot.level) < here.roof.min(there.roof)).collect::<Vec<(Place, Floor)>>()
        };
        // Every tile come to from `starts`, each stepped to from one
        // `step` allows it from.
        let spread = |starts: Vec<Place>, step: &dyn Fn(&Floor, &Floor) -> bool| {
            let mut seen: HashSet<Place> = starts.iter().copied().collect();
            let mut queue = VecDeque::from(starts);
            while let Some(here) = queue.pop_front() {
                for (next, floor) in beside(here) {
                    if step(&columns[&(here.0, here.1)][here.2], &floor) && seen.insert(next) {
                        queue.push_back(next);
                    }
                }
            }
            seen
        };
        for (&(q, r), tiles) in &columns {
            let bored = island.dry(q, r).under.iter().filter(|floor| floor.bored).count();
            assert_eq!(tiles.iter().filter(|floor| floor.bored).count(), bored, "water shuts the way under ground at ({q}, {r})");
        }
        let tiles = || columns.iter().flat_map(|(&(q, r), tiles)| tiles.iter().enumerate().map(move |(k, floor)| ((q, r, k), floor)));
        // The level water stands at to go in at a tile it ends at, or over
        // one it runs over.
        let water = |floor: &Floor| if floor.spot.sea() { Some(0) } else { floor.spot.water.map(|water| water.0).or(floor.bored.then_some(floor.spot.level)) };
        let ends = tiles().filter(|(_, floor)| floor.spot.sea() || floor.bored).map(|(tile, _)| tile).collect();
        let runs_on = spread(ends, &|here, up| up.spot.water.is_some() && water(up) >= water(here));
        let low = island.cloud.points.iter().min_by(|a, b| a.z.total_cmp(&b.z)).expect("a point");
        let (q, r) = island.cloud.tile_at(low.x, low.y);
        let left = spread(vec![(q, r, 0)], &|here, from| {
            let (to, at) = (footing(&here.spot), footing(&from.spot));
            !from.spot.sea() && to - at <= JUMP as i32 && here.roof.min(from.roof).saturating_sub(to.max(at)) >= HEADROOM
        });
        // Whether a way runs over a tile, dry, and the level it stands at.
        let way = |(q, r): (i32, i32), floor: &Floor| island.dry(q, r).tiles().find(|dry| dry.roof == floor.roof).filter(|dry| dry.spot.road).map(|dry| dry.spot.level);
        let (mut rivers, mut roofed) = (0, 0);
        for ((q, r, k), floor) in tiles() {
            let spot = floor.spot;
            let Some((level, surface, run)) = spot.water else { continue };
            roofed += usize::from(k > 0);
            assert!(level > spot.level && (surface - level as f64).abs() <= 0.5, "water at {level} ({surface}) over ground at {}", spot.level);
            if run == (0.0, 0.0) {
                let holds = |side: &Floor| side.spot.water.is_some() || side.spot.level >= level;
                assert!(beside((q, r, k)).iter().all(|(_, side)| holds(side)), "a lake at ({q}, {r}) stands at {level} over dry ground");
                continue;
            }
            rivers += 1;
            for ((sq, sr, _), side) in beside((q, r, k)) {
                let ways = way((q, r), floor).zip(way((sq, sr), &side)).filter(|&(here, there)| common::grid::walked(here, there));
                assert!(ways.is_none() || side.spot.level <= spot.level + 1, "the way at ({q}, {r}) climbs from its ford by more than a walk");
                assert!(side.spot.water.is_some() || side.spot.sea() || side.spot.level + 1 >= level || side.bored, "the river at ({q}, {r}) falls from {level} to dry ground");
            }
            assert!(runs_on.contains(&(q, r, k)), "the river at ({q}, {r}) runs nowhere");
            assert!(left.contains(&(q, r, k)), "no way out of the river at ({q}, {r}), its water at {level}");
        }
        assert!(rivers > 0, "the island at {:?} has a spring and no river", island.centre);
        roofed
    }
}
