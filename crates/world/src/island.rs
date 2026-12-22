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
//! and rock where it has not.
//!
//! A point is a **flat**: the ground about it stands level at its height
//! as far as it is wide, its edge wandering. What a point is says what
//! stands there: a nest at a den's middle, the island its colony
//! ([`Island::den_at`]); a crag's boulders, every slot rock at its core
//! and thinning to scattered stones at its edge ([`Island::cover_at`]).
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
//! And where the land lies a span's height under a stride ([`SPAN`]),
//! the way stands over it as a span of rock with the land open beneath.
//! The ground within a way's width is level across and its tiles are
//! kept clear.
//!
//! **Water.** A spring is a point too. Its water runs from plateau to
//! plateau, each time to the lowest beside it, down to the sea, in a
//! bed a level deep. Over flat ground it winds about its line
//! ([`WINDS`]), and it meets a face straight and falls where the land
//! does. It never climbs: it runs at the lowest land it has crossed, in
//! a cut through any that stands higher, and it wears away a slab that
//! juts over its fall. Where no plateau beside it lies lower the water stands: a
//! lake rises over the plateaus round it, lowest first, until one has
//! lower ground beside it, and runs on from there. A river crossing a
//! way fords it.
//!
//! The sea is the ground below zero, with its surface at zero.

use std::collections::HashMap;
use std::f64::consts::PI;

use common::den::{Habitat, Site as Den};
use common::grid::{HEADROOM, JUMP};
use common::{Cover, HexLattice, Rock, TILE_SLOTS};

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

/// How high the ground stands at the shore, clear of the sea.
const STRAND: f64 = 1.6;

/// How far out toward the shore a way may turn, as a share of the way
/// there.
const INSHORE: f64 = 0.85;

/// How many points draw the shore.
const SHORE: usize = 60;

/// How far either side of its line a way is level across, in tiles.
const ROAD: f64 = 2.6;

/// How far past a way's width the land beside it runs to its height, in
/// tiles, where the two stand no more levels apart than that.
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

/// How many dens and how many crags an island has, fewest and most.
const DENS: [usize; 2] = [2, 6];
const CRAGS: [usize; 2] = [1, 3];

/// How wide the level ground about a den is, and a crag across from its
/// middle to its last stone, narrowest and widest, in tiles.
const DEN_WIDE: [f64; 2] = [8.0, 12.0];
const CRAG_WIDE: [f64; 2] = [6.0, 10.0];

/// How far into a crag every slot is rock, its core, which no one walks
/// into, and how far in its scattered edge begins: one at its middle and
/// nought at its edge.
const CRAG_CORE: f64 = 0.8;
const SCATTER: f64 = 0.08;

/// How near a peak a den stands to be a range's, and how near a river to
/// be a river's, in tiles.
const RANGE: f64 = 70.0;
const WATERSIDE: f64 = 16.0;

/// How many springs an island has, fewest and most, how high one rises,
/// lowest and highest, in levels, and how wide the level ground about it
/// is, in tiles.
const SPRINGS: [usize; 2] = [1, 3];
const SPRING_HIGH: [f64; 2] = [12.0, 60.0];
const SPRING_WIDE: [f64; 2] = [4.0, 6.0];

/// How far to either side of its line a river lies, in tiles, and how
/// far under the land it runs over its surface lies, in levels.
const RIVER: f64 = 1.6;
const BANK: f64 = 0.3;

/// How far a river winds off its line to either side at the most, in
/// tiles, far from any face, and how long a bend is: long enough that
/// no bend folds back over the line.
const WINDS: f64 = 6.0;
const WOUND: f64 = 40.0;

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
    pub const BOULDERS: u64 = 0x626f_756c;
}

/// What an island's seed is turned by for each noise of its land: the
/// roll of its ground, the edge of its flats, the country that slopes,
/// the wander of its treads, long and short, its brows, where a tread's edge strays to along x and y, and
/// where a river winds to.
mod noise {
    pub const ROLL: u64 = 5;
    pub const EDGE: u64 = 6;
    pub const COUNTRY: u64 = 7;
    pub const WANDER: [u64; 2] = [8, 9];
    pub const BROWS: u64 = 11;
    pub const STRAY: [u64; 2] = [12, 13];
    pub const WINDS: [u64; 2] = [14, 15];
}

/// What a point of the cloud is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Kind {
    /// The top of high ground.
    Peak,
    /// A place to stand and to build.
    Landing,
    /// Where creatures den: level ground with a nest at its middle.
    Den,
    /// A crag: a knot of rock standing out of level ground, thinning to
    /// scattered stones at its edge.
    Crag,
    /// Where water rises: it runs from here down the land to the sea,
    /// filling what hollows it meets on the way.
    Spring,
}

/// A point of the cloud: a place in the island, in tiles from its seat,
/// its height, and how far about it the ground is level, in tiles.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub kind: Kind,
    pub wide: f64,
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
    /// Which of the ground's plateaus it is.
    of: u32,
}

/// A tile of an island.
#[derive(Clone, Debug)]
pub struct Spot {
    /// The level it stands at: under zero is the sea's floor.
    pub level: i32,
    /// The height its ground runs through before it is rounded.
    pub surface: f64,
    /// Whether a way runs over it.
    pub road: bool,
    /// The floors of the ways under it, where any pass beneath, highest
    /// first, each a tile of its own in the column under this one: the
    /// height it runs through, and the level the rock over it begins at.
    pub under: Vec<(f64, i32)>,
    /// The water over it, where any lies: the level its surface stands
    /// at, the height that surface runs through, and the way it runs,
    /// nowhere where it stands still.
    pub water: Option<(i32, f64, (f64, f64))>,
}

impl Spot {
    pub fn sea(&self) -> bool {
        self.level < 0
    }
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
        let mut by: Vec<Stood> = found.iter().map(|&k| Stood { of: k, ..self.runs[k as usize].by(x, y) }).collect();
        let reach = by.iter().map(|stood| stood.far).fold(f64::INFINITY, f64::min) + 3.0 * WIDEST;
        by.retain(|stood| stood.far <= reach);
        by.sort_by(|a, b| a.far.total_cmp(&b.far));
        by
    }

    /// Where water runs and where it stands on this ground, risen at each
    /// of `springs`, the first `shore` plateaus the sea's bed: the course
    /// of each spring's river, its legs in order and whether each runs
    /// through a lake, at that lake's level; and the level of each lake
    /// by the plateaus it lies over.
    ///
    /// Water runs from a plateau to the lowest beside it, crossing from
    /// one to the next midway between their sites, down to the sea. On a
    /// plateau with none lower beside it the water stands, and rises
    /// over the plateaus round it, lowest first, until one of them has
    /// lower ground beside it: the lake stands at that one's height and
    /// runs on from it. A river that comes to ground another already
    /// runs over joins it there.
    fn watered(&self, shore: usize, springs: impl Iterator<Item = (f64, f64)>) -> (Vec<Vec<([Site; 2], bool)>>, HashMap<u32, f64>) {
        let at = |k: usize| self.runs[k].from;
        // Which plateaus lie beside which: no two sites share a place
        // and no four a circle, each moved by a part of a tile its own
        // count gives.
        let places: Vec<(f64, f64)> = (0..self.runs.len()).map(|k| (at(k).x + 0.37 * (k as f64 * 0.618).fract(), at(k).y + 0.37 * (k as f64 * 0.414).fract())).collect();
        let mut beside = vec![Vec::new(); self.runs.len()];
        for [a, b, c] in triangulate(&places) {
            for (i, j) in [(a, b), (b, c), (c, a)] {
                beside[i].push(j);
                beside[j].push(i);
            }
        }
        let lower = |k: usize, than: f64, but: &std::collections::BTreeSet<usize>| beside[k].iter().copied().filter(|n| !but.contains(n) && at(*n).z < than).min_by(|a, b| at(*a).z.total_cmp(&at(*b).z));
        let midway = |a: usize, b: usize| Site { x: (at(a).x + at(b).x) / 2.0, y: (at(a).y + at(b).y) / 2.0, z: at(b).z };
        let (mut courses, mut lakes) = (Vec::new(), HashMap::new());
        // Where the river over each plateau leaves it.
        let mut left: HashMap<usize, Site> = HashMap::new();
        let none = std::collections::BTreeSet::new();
        for (x, y) in springs {
            let Some(mut here) = (0..self.runs.len()).min_by(|a, b| (at(*a).x - x).span(at(*a).y - y).total_cmp(&(at(*b).x - x).span(at(*b).y - y))) else { continue };
            let mut from = at(here);
            let mut legs = Vec::new();
            for _ in 0..self.runs.len() {
                if let Some(&joined) = left.get(&here) {
                    legs.push(([from, joined], false));
                    break;
                }
                if here < shore {
                    legs.extend([([from, at(here)], false), ([at(here), self.runs[here].to], false)]);
                    break;
                }
                if let Some(next) = lower(here, at(here).z, &none) {
                    let to = midway(here, next);
                    legs.push(([from, to], false));
                    left.insert(here, to);
                    (from, here) = (to, next);
                    continue;
                }
                // A hollow: the water stands and rises to where it runs
                // out.
                legs.push(([from, at(here)], false));
                // In order, so the lowest of the rim is the same one
                // however often the island is solved.
                let mut under = std::collections::BTreeSet::from([here]);
                let mut level = at(here).z;
                let out = loop {
                    let rim = under.iter().flat_map(|&k| beside[k].iter().copied()).filter(|n| !under.contains(n)).min_by(|a, b| at(*a).z.total_cmp(&at(*b).z));
                    let Some(rim) = rim else { break None };
                    level = level.max(at(rim).z);
                    if rim < shore || lower(rim, level, &under).is_some() {
                        break Some(rim);
                    }
                    under.insert(rim);
                };
                for &k in &under {
                    let stands: &mut f64 = lakes.entry(k as u32).or_insert(level);
                    *stands = stands.max(level);
                }
                let Some(out) = out else { break };
                // Through the lake to where it runs out, at its level.
                legs.push(([Site { z: level, ..at(here) }, at(out)], true));
                (from, here) = (at(out), out);
            }
            courses.push(legs);
        }
        (courses, lakes)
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
        Stood { x: sx, y: sy, z: self.from.z + (self.to.z - self.from.z) * along, far: (x - sx).span(y - sy), of: 0 }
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
    /// The legs of its rivers, by the buckets they reach, and the level
    /// each of its lakes stands at, by the plateaus it lies over.
    rivers: HashMap<(i32, i32), Vec<[Site; 2]>>,
    lakes: HashMap<u32, f64>,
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

        // The tree of ways through the points that asks the least way
        // made.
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
        // How long the way between two points must be. Two the triangles
        // do not join are joined straight and under the land, most of
        // the way, or after every other.
        let apart = |&(i, j): &(usize, usize)| {
            let (a, b) = (&cloud.points[i], &cloud.points[j]);
            let (far, need) = ((a.x - b.x).span(a.y - b.y), (a.z - b.z).abs() / GRADE);
            if sides.contains(&(i, j)) {
                return far.max(need);
            }
            let through = strides(&[spot(a), spot(b)]);
            let under = through.iter().filter(|&&stride| deep(stride)).count();
            if SLACK * need <= far && 2 * under > through.len() { far } else { 1e6 + far.max(need) }
        };
        // Each way is the first, of those asking the least way made,
        // that is long enough for its climb and runs clear of every way
        // laid before it and of every point but its own ends: none where
        // no way does, and a way is never laid through another.
        type At = (f64, f64, f64);
        let mut lines: Vec<Vec<At>> = Vec::new();
        let lay = |lines: &[Vec<At>], ends: &mut dyn Iterator<Item = (At, At)>| {
            for (a, b) in ends {
                for shape in 0..SHAPES + 2 {
                    let way = if shape < SHAPES { climb(a, b, shape, kept) } else { wound(a, b, shape % 2 == 0, kept) };
                    if GRADE * long(&way.iter().copied().map(flat).collect::<Vec<_>>()) >= (b.2 - a.2).abs() && clear(&way, lines, &cloud.points) {
                        return Some(way);
                    }
                }
            }
            None
        };
        let mut ways: Vec<Vec<At>> = Vec::new();
        let mut joints: Vec<At> = Vec::new();
        let mut on: Vec<usize> = Vec::from_iter(cloud.points.first().map(|_| 0));
        while on.len() < cloud.points.len() {
            // To each point not yet on the tree, from a point that is or
            // from anywhere along a way.
            let mut joins: Vec<(f64, At, At)> = Vec::new();
            for i in (0..cloud.points.len()).filter(|i| !on.contains(i)) {
                let to = spot(&cloud.points[i]);
                joins.extend(on.iter().map(|&j| (apart(&(i, j)), spot(&cloud.points[j]), to)));
                joins.extend(joints.iter().map(|&from: &At| ((from.0 - to.0).span(from.1 - to.1).max((from.2 - to.2).abs() / GRADE), from, to)));
            }
            joins.sort_by(|a, b| a.0.total_cmp(&b.0));
            let Some(line) = lay(&lines, &mut joins.iter().map(|&(_, from, to)| (from, to))) else { break };
            let reached = line.last().and_then(|end| cloud.points.iter().position(|p| spot(p) == *end));
            on.extend(reached);
            let way = strides(&line);
            joints.extend(&way[1..way.len() - 1]);
            ways.push(way);
            lines.push(line);
        }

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

        let springs = cloud.points.iter().filter(|p| p.kind == Kind::Spring).map(|p| (p.x, p.y));
        let (courses, lakes) = ground.watered(count, springs);
        let mut island = Island { centre, cell, seed, cloud, ways, rock, ground, lanes: bucketed(over), burrows: bucketed(under), rivers: HashMap::new(), lakes };
        island.rivers = bucketed(island.levelled(&courses));
        island
    }

    /// The legs of the rivers along `courses`, each the legs of one from
    /// its spring down and whether each runs through a lake, cut where
    /// the land along it falls: every leg level at the height its water
    /// runs at there, the lowest land the river has crossed so far, or
    /// its lake's level. So a river never climbs.
    fn levelled(&self, courses: &[Vec<([Site; 2], bool)>]) -> Vec<[Site; 2]> {
        let mut legs = Vec::new();
        for course in courses {
            let mut level = f64::INFINITY;
            for &([a, b], lake) in course {
                if lake {
                    level = level.min(a.z);
                    legs.push([Site { z: level, ..a }, Site { z: level, ..b }]);
                    continue;
                }
                let steps = (b.x - a.x).span(b.y - a.y).ceil().max(1.0) as usize;
                let mut from = a;
                for k in 0..=steps {
                    let t = k as f64 / steps as f64;
                    let at = Site { x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t, z: 0.0 };
                    let land = self.land((at.x, at.y)).map_or(0.0, |(land, _)| land.round());
                    if land < level {
                        if k > 0 {
                            legs.push([Site { z: level, ..from }, Site { z: level, ..at }]);
                        }
                        (level, from) = (land, at);
                    }
                }
                legs.push([Site { z: level, ..from }, Site { z: level, ..b }]);
            }
        }
        legs
    }

    fn local(&self, q: i32, r: i32) -> (f64, f64) {
        hex_to_world(q - self.centre.0, r - self.centre.1)
    }

    fn tile_at(&self, x: f64, y: f64) -> (i32, i32) {
        let (ox, oy) = hex_to_world(self.centre.0, self.centre.1);
        crate::world_to_hex(ox + x, oy + y)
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
    /// nearest point it lies in the width of. The flat lies level at the
    /// point's height as far as it is wide, whatever plateau a way's
    /// stride would stand there.
    fn flat(&self, (x, y): (f64, f64)) -> Option<f64> {
        let flats = self.cloud.points.iter().map(|p| ((p.x - x).span(p.y - y), p));
        // Its edge wanders in and out of its width.
        let edge = (EDGE[0] + EDGE[1]) / 2.0 + (EDGE[1] - EDGE[0]) / 2.0 * simplex_2d(x / 9.0, y / 9.0, self.seed ^ noise::EDGE);
        let own = flats.filter(|(far, p)| *far <= p.wide * edge);
        own.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, p)| p.z)
    }

    /// How far the ground rolls off its resolved height at a place.
    fn roll(&self, (x, y): (f64, f64)) -> f64 {
        ROLL * simplex_2d(x / 24.0, y / 24.0, self.seed ^ noise::ROLL)
    }

    /// The land at a place, apart from the ways, a point's flat or the
    /// ground's tread, and the slab that stands over it, where one does.
    /// Where the sea lies there, the height of its floor.
    ///
    /// Slabs stand in stretches of brows and off every point's flat:
    /// the land the place would lie on were every face's edge a few
    /// tiles further out. So the slabs are the land itself, moved: whole
    /// along every edge, each level with the land behind it.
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
        let by = self.strayed((x, y));
        let treads = self.treads((x, y), roll);
        let land = terraced(&by, &treads, 0.0);
        // A slab juts no further than half as far as the place lies off
        // a flat, so its reach changes by less than a tile from one tile
        // to the next and every tile of it joins the slab behind it.
        let off = self.cloud.points.iter().map(|p| (p.x - x).span(p.y - y) - p.wide * EDGE[1]).fold(f64::INFINITY, f64::min);
        let jut = (JUT * simplex_2d(x / BROWS, y / BROWS, self.seed ^ noise::BROWS)).min(off / 2.0);
        Ok((land, (jut > 0.0).then(|| terraced(&by, &treads, jut)).filter(|&slab| slab > land)))
    }

    /// The plateaus by a place. A plateau's outline strays in the plan:
    /// the ground is read whole at the place strayed to.
    fn strayed(&self, (x, y): (f64, f64)) -> Vec<Stood> {
        let stray = |k: u64| STRAY * simplex_2d(x / 34.0, y / 34.0, self.seed ^ k);
        self.ground.by(x + stray(noise::STRAY[0]), y + stray(noise::STRAY[1]))
    }

    /// The water over the tile `top` at a place, and the tile as it lies
    /// under it. A river is as wide as [`RIVER`] about its line: its bed
    /// lies a level under the land it runs over, a way it crosses too,
    /// and its surface a little under that land, so it falls where the
    /// land does, and never climbs: land higher than the plateau it came
    /// off it runs through in a cut. A lake stands level over every tile of its plateaus
    /// that lies under it. `slab` is whether the tile is a slab over the
    /// land, which a river wears away. At the shore's own level the sea
    /// comes up its bed, round any flat there.
    fn watered(&self, (x, y): (f64, f64), top: Spot, slab: bool) -> Spot {
        if top.sea() {
            return top;
        }
        let owner = || self.strayed((x, y)).first().map(|stood| stood.of);
        if let Some(level) = (!self.lakes.is_empty()).then(owner).flatten().and_then(|owner| self.lakes.get(&owner)).map(|level| level.round() as i32).filter(|&level| level > top.level) {
            return Spot { water: Some((level, level as f64, (0.0, 0.0))), ..top };
        }
        // A river winds about its line over flat ground: it is read
        // where the place wanders to, no further than half as far as the
        // place lies from the nearest face, the edge of a plateau at
        // another height, so it meets a face straight and never winds
        // up or down one.
        let by = self.strayed((x, y));
        let faces = by.split_first().into_iter().flat_map(|(own, rest)| rest.iter().filter(move |other| (other.z - own.z).abs() >= JUMP as f64).map(move |other| up(own, other, (other.x - own.x).span(other.y - own.y).max(1e-9))));
        let inside = faces.fold(f64::INFINITY, f64::min);
        let wind = |k: u64| WINDS.min(inside / 2.0) * simplex_2d(x / WOUND, y / WOUND, self.seed ^ k);
        let flat = || self.flat((x, y)).is_some();
        let (x, y) = (x + wind(noise::WINDS[0]), y + wind(noise::WINDS[1]));
        let legs = self.rivers.get(&(bucket(x), bucket(y))).into_iter().flatten();
        let nearest = legs.map(|&[a, b]| (beside_leg((x, y), (a.x, a.y, a.z), (b.x, b.y, b.z)).0, a.z, (b.x - a.x, b.y - a.y))).min_by(|a, b| a.0.total_cmp(&b.0));
        let Some((_, source, run)) = nearest.filter(|&(far, ..)| far <= RIVER) else { return top };
        let source = source.round() as i32;
        // A river wears a slab away: where it runs the land under the
        // slab is the tile, open to the sky, and the water falls to it.
        let top = match top.under.split_first() {
            Some((&(land, _), under)) if slab => Spot { level: land.round().max(1.0) as i32, surface: land, road: false, under: under.to_vec(), water: None },
            _ => top,
        };
        // Over a way under the land it runs only where the rock is
        // thick enough for its bed.
        if top.under.iter().any(|&(_, roof)| roof >= top.level.min(source) - 1) {
            return top;
        }
        // Water never stands higher than the lowest land its river has
        // crossed: over higher land it runs in a cut down to that.
        let level = top.level.min(source);
        if level <= 1 {
            // At the shore's own level its bed is the sea's, but for a
            // point's flat, which it crosses dry.
            return if flat() { top } else { Spot { level: -1, surface: -1.0, road: false, ..top } };
        }
        Spot { level: level - 1, surface: top.surface.min(level as f64) - 1.0, road: false, water: Some((level, level as f64 - BANK, run)), ..top }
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

    /// The tile at (q, r): its ground, a way's where one runs over it,
    /// and the floors of the ways under it, each with its headroom and
    /// more beneath what stands over it, the rock over it arched from the
    /// way's sides to its middle and never thinner than a level. Where
    /// the land stands less than a headroom over the highest such way,
    /// or under it, that way is open to the sky and its floor is the
    /// tile; a way too near under another has no floor of its own there.
    /// Under a slab's brow the tile is the slab's top and the land is
    /// the first floor beneath it.
    pub fn at(&self, q: i32, r: i32) -> Spot {
        let (x, y) = self.local(q, r);
        let on = |height: f64| Spot { level: height.round().max(1.0) as i32, surface: height, road: true, under: Vec::new(), water: None };
        let open = |height: f64| Spot { level: height.round().max(1.0) as i32, surface: height, road: false, under: Vec::new(), water: None };
        let near = Self::beside(&self.lanes, (x, y), ROAD + SHOULDER);
        // A slab too low over the land for the land to lie open under
        // it is the land.
        let (land, slab) = match self.land((x, y)) {
            Ok((land, slab)) => (Ok(slab.filter(|&slab| ((open(slab).level - open(land).level) as f64) < SPAN).unwrap_or(land)), slab),
            Err(floor) => (Err(floor), None),
        };
        let mut top = match (near.first().filter(|way| way.0 <= ROAD), land) {
            (Some(&(_, height)), _) => on(height),
            // Beside a way the land runs to the way's height as a
            // shoulder, where that is a slope to walk.
            (None, Ok(height)) => open(match near.first() {
                Some(&(far, way)) if (height - way).abs() <= SHOULDER => way + (height - way) * (far - ROAD) / SHOULDER,
                _ => height,
            }),
            // Land stands from the first level up and the sea's floor from
            // the first down: nothing lies in the sea's own plane.
            (None, Err(surface)) => return Spot { level: ((surface - 1.5).round() as i32).max(-DEPTH as i32), surface, road: false, under: Vec::new(), water: None },
        };
        // A way that stands a span's height over the land is a span of
        // rock, and the land lies beneath it.
        if let (true, Ok(land)) = (top.road, land) {
            if top.level as f64 - open(land).level as f64 >= SPAN {
                top.under = vec![(land, top.level - THICK)];
            }
        }
        // Under a brow the tile is the slab's, and what stood here lies
        // beneath it with the slab's foot for its roof.
        let slab = slab.map(open).filter(|slab| top.under.is_empty() && slab.level as f64 - top.level as f64 >= SPAN);
        if let Some(slab) = slab.clone() {
            top = Spot { under: vec![(top.surface, slab.level - THICK)], ..slab };
        }
        let mut floors = Self::beside(&self.burrows, (x, y), ROAD);
        floors.sort_by(|a, b| b.1.total_cmp(&a.1));
        let mut over = top.under.last().map_or(top.level, |&(floor, _)| on(floor).level);
        let jutting = !top.under.is_empty();
        for (k, (off, floor)) in floors.into_iter().enumerate() {
            let level = on(floor).level;
            if over - level > HEADROOM {
                let arch = (ARCH * (1.0 - (off / ROAD) * (off / ROAD))).round() as i32;
                top.under.push((floor, (level + HEADROOM + arch).min(over - 1)));
                over = level;
            } else if k == 0 && jutting {
                // Open to the air under the brow: the way is the ground
                // there.
                top.under[0].0 = floor;
                over = level;
            } else if k == 0 && !top.road {
                top = on(floor);
                over = level;
            }
        }
        self.watered((x, y), top, slab.is_some())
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

    /// What stands in the slots of the tile at (q, r), which is `spot`:
    /// a crag's boulders, every slot at its core and thinning to none at
    /// its edge, each slot by its own hash. A way is kept clear, and
    /// water holds none.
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
        if cover.is_empty() { cover } else { cover.with_rock(self.rock_at(spot.level)) }
    }

    /// The den site the tile at (q, r) is, where it is one: the tile a
    /// den point stands on. The island is its colony, and the point's
    /// place among the island's dens its number. Its ground is a
    /// river's where one runs near, or the hard rock of the heights, or
    /// a range's where a peak stands near, or open land.
    pub fn den_at(&self, q: i32, r: i32) -> Option<Den> {
        let dens = self.cloud.points.iter().filter(|p| p.kind == Kind::Den);
        let (nth, den) = dens.enumerate().find(|(_, p)| self.tile_at(p.x, p.y) == (q, r))?;
        let peaks = self.cloud.points.iter().filter(|p| p.kind == Kind::Peak);
        let waterside = self.rivers.values().flatten().any(|&[a, b]| beside_leg((den.x, den.y), (a.x, a.y, a.z), (b.x, b.y, b.z)).0 <= WATERSIDE);
        let habitat = if waterside {
            Habitat::River
        } else if den.z >= 30.0 {
            Habitat::Rock
        } else if peaks.map(|p| (p.x - den.x).span(p.y - den.y)).fold(f64::INFINITY, f64::min) <= RANGE {
            Habitat::Range
        } else {
            Habitat::Open
        };
        Some(Den { habitat, colony: self.cell, nth: nth as u8 })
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
                Point { x, y, z: within(PEAK_HIGH[0], PEAK_HIGH[1], high), kind: Kind::Peak, wide: SUMMIT }
            } else {
                let wide = if broad < BROAD { within(WIDE[2], WIDE[3], wide) } else { within(WIDE[0], WIDE[1], wide) };
                Point { x, y, z: within(LANDING_HIGH[0], LANDING_HIGH[1], lowly(high)), kind: Kind::Landing, wide }
            }
        })
        .collect::<Vec<Point>>();
    // Dens and crags are drawn after every peak and landing, so those
    // stand where they would with none.
    let dens = within(DENS[0] as f64, (DENS[1] + 1) as f64, draw()) as usize;
    let crags = within(CRAGS[0] as f64, (CRAGS[1] + 1) as f64, draw()) as usize;
    let more = (0..dens + crags).map(|k| {
        let (angle, out) = (2.0 * PI * draw(), draw().sqrt());
        let (x, y) = (0.92 * out * reach(angle) * angle.cosine(), 0.92 * out * reach(angle) * angle.sine());
        let (z, wide) = (within(LANDING_HIGH[0], LANDING_HIGH[1], lowly(draw())), draw());
        if k < dens {
            Point { x, y, z, kind: Kind::Den, wide: within(DEN_WIDE[0], DEN_WIDE[1], wide) }
        } else {
            Point { x, y, z, kind: Kind::Crag, wide: within(CRAG_WIDE[0], CRAG_WIDE[1], wide) }
        }
    });
    let mut points: Vec<Point> = points.into_iter().chain(more.collect::<Vec<_>>()).collect();
    // And the springs after those.
    let springs = within(SPRINGS[0] as f64, (SPRINGS[1] + 1) as f64, draw()) as usize;
    for _ in 0..springs {
        let (angle, out) = (2.0 * PI * draw(), draw().sqrt());
        let (x, y) = (0.92 * out * reach(angle) * angle.cosine(), 0.92 * out * reach(angle) * angle.sine());
        points.push(Point { x, y, z: within(SPRING_HIGH[0], SPRING_HIGH[1], draw()), kind: Kind::Spring, wide: within(SPRING_WIDE[0], SPRING_WIDE[1], draw()) });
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashSet, VecDeque};

    const S: u64 = 0x9E3779B97F4A7C15;
    const CELLS: [CellId; 8] = [(0, 0), (1, 0), (-3, 2), (7, -5), (12, 9), (-8, -8), (4, 4), (-2, 6)];

    fn islands() -> impl Iterator<Item = Island> {
        let lattice = HexLattice::new(ISLAND_CELL);
        CELLS.into_iter().filter_map(move |cell| Island::of(&lattice, cell, S))
    }

    /// Every land tile reached from the ground at `from` at a walk up and
    /// any drop down, over the tiles `at` gives, each its place and its
    /// level: a column's ground, and the floors of the ways under it,
    /// each stepped to from under the rock over it.
    fn walked(at: impl Fn(i32, i32) -> Spot, from: (i32, i32)) -> HashSet<(i32, i32, i32)> {
        let tiles = |q: i32, r: i32| {
            let spot = at(q, r);
            let floors = spot.under.iter().map(|&(floor, roof)| (floor.round() as i32, Some(roof)));
            (!spot.sea()).then_some((spot.level, None)).into_iter().chain(floors).collect::<Vec<_>>()
        };
        let start = (from.0, from.1, at(from.0, from.1).level);
        let mut seen = HashSet::from([start]);
        let mut queue = VecDeque::from([start]);
        while let Some((q, r, here)) = queue.pop_front() {
            for d in DIRECTIONS {
                for (level, roof) in tiles(q + d.0, r + d.1) {
                    if level - here <= 1 && roof.is_none_or(|roof| here < roof) && seen.insert((q + d.0, r + d.1, level)) {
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
                assert_eq!((here.level, here.surface.to_bits(), here.road, here.under.iter().map(|(floor, roof)| (floor.to_bits(), *roof)).collect::<Vec<_>>()), (there.level, there.surface.to_bits(), there.road, there.under.iter().map(|(floor, roof)| (floor.to_bits(), *roof)).collect::<Vec<_>>()));
            }
        }
    }

    /// Every point of an island's cloud is walked to from any other, the
    /// highest peak from the lowest landing, and stands at its height.
    #[test]
    fn every_point_is_walked_to() {
        for island in islands() {
            let tile = |p: &Point| island.tile_at(p.x, p.y);
            let Some(low) = island.cloud.points.iter().min_by(|a, b| a.z.total_cmp(&b.z)) else { continue };
            let walked = walked(|q, r| island.at(q, r), tile(low));
            for p in &island.cloud.points {
                let (q, r) = tile(p);
                let stands = island.at(q, r);
                // Its ground, or the river that runs over it in a bed.
                assert!((stands.surface - p.z).abs().min(stands.water.map_or(f64::INFINITY, |water| (water.1 - p.z).abs())) < 1.0, "the {:?} at ({:.0}, {:.0}) on the island at {:?} stands off its height", p.kind, p.x, p.y, island.centre);
                assert!(walked.contains(&(q, r, island.at(q, r).level)), "no walk to the {:?} at ({:.0}, {:.0}, {:.0}) on the island at {:?}", p.kind, p.x, p.y, p.z, island.centre);
            }
        }
    }

    /// Ways run under the land: the islands hold tiles with a floor
    /// beneath them, each with its headroom or more of air and rock over
    /// that under the ground, and where a way comes out from under, its
    /// floor is the ground.
    #[test]
    fn a_way_under_the_land_keeps_its_roof() {
        let (mut hollow, mut mouths) = (0, 0);
        for island in islands() {
            for q in (-300..300).step_by(2) {
                for r in (-300..300).step_by(2) {
                    let at = |q: i32, r: i32| island.at(island.centre.0 + q, island.centre.1 + r);
                    let here = at(q, r);
                    let mut over = here.level;
                    for &(floor, roof) in &here.under {
                        hollow += 1;
                        assert!(roof - floor.round() as i32 >= HEADROOM && roof < over);
                        over = floor.round() as i32;
                        mouths += DIRECTIONS.iter().filter(|d| { let out = at(q + d.0, r + d.1); out.under.is_empty() && out.road && (out.surface - floor).abs() <= 1.0 }).count();
                    }
                }
            }
        }
        assert!(hollow > 0 && mouths > 0, "{hollow} tiles over a way and {mouths} of them at its mouth");
    }

    /// Every island with a spring has water, and all of it lies over
    /// its tile: a river's surface a level over its bed, a lake's over
    /// every tile it covers.
    #[test]
    fn a_spring_waters_its_island() {
        for island in islands() {
            if !island.cloud.points.iter().any(|p| p.kind == Kind::Spring) {
                continue;
            }
            let mut wet = 0;
            for q in (-300..300).step_by(2) {
                for r in (-300..300).step_by(2) {
                    let spot = island.at(island.centre.0 + q, island.centre.1 + r);
                    if let Some((level, surface, _)) = spot.water {
                        assert!(level > spot.level && (surface - level as f64).abs() <= 0.5, "water at {level} ({surface}) over ground at {}", spot.level);
                        wet += 1;
                    }
                }
            }
            assert!(wet > 0, "the island at {:?} has a spring and no water", island.centre);
        }
    }
}
