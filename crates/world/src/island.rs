//! The islands: the world, one island to a cell, each solved from a
//! cloud of points.
//!
//! Each cell has a seat, a place near its middle, and a tile is the ground
//! of the seat nearest it. An island may reach from its seat to within half
//! a strait of the line midway to each seat beside it, less the bays in
//! its shore and what its form leaves of that ([`crate::compose`]); a cell in
//! a few is open sea in an island's place.
//!
//! An island's **cloud** is its shore and its points ([`Cloud`]): each
//! point a place inside the shore, a height, a width and what it is
//! ([`Kind`]), a landing, a crag or a spring,
//! every one of them drawn from the world's seed and the island's cell
//! with no regard to any other. Nothing in the cloud is arranged, and what
//! its odds are drawn to is [`crate::compose`]'s; making
//! ground of it is the solver's work ([`Island::solve`]), and the same
//! cloud solves to the same ground.
//!
//! **One pass.** The solve is a plan and then its building, once
//! ([`Island::solve`]). The plan weighs points, lines and tunnels for as long
//! as it takes, and is final before a tile is made: nothing is built to see
//! whether it holds, tried and taken back, or solved again. All ground is come
//! to, on foot, by a bouncer or by a glide. What nothing comes to
//! ([`Island::lost`]) is a fault of the plan, which did not know something it
//! could have.
//!
//! **What a point is.** The cloud says only where one lies, how high and how
//! wide, and one rule says what each is ([`Claims`]). Points that ask for some
//! of the same ground near one height are made one, from the lowest up: the
//! lowest keeps its place and height, and has as much ground as all of them
//! asked for ([`Island::left`] are the rest). Of those that keep theirs, one whose middle
//! is under a higher one's ground is a cavern, and the ground over it goes on to
//! past its walls. Any other has all the ground it asks for but what a higher
//! one lies over. So the ground is laid whole, then the caverns are hollowed in
//! it, then the ways are cut. Whatever else a point brings, its stones, its
//! water or its wood, it brings to the open ground at its spot.
//!
//! **The tree.** The solver joins the points that have open ground into one tree,
//! and the tree is what the ground is made of: every place belongs to the stretch
//! of it that lies nearest and stands at the height that has there. So from
//! anywhere the ground lies level all the way to a line, and none is made that
//! nothing joins. A line climbs by a few **terraces** ([`PLATFORM`]) with a slope
//! between each two ([`Slope`]), a slope to walk where the line passes and
//! closing into a cliff either side ([`FAN`]). Nothing marks a line but that, and
//! that it is kept clear.
//!
//! A line is level over the ground of the points at its ends and climbs between.
//! It is straight where they stand far enough apart for that ([`CLIMBS`]), or goes
//! round the higher of them, or in legs across the line between them. The first
//! comes up from the shore, so all that is joined is come to from the sea. From
//! there the highest are joined first, each by the line that asks the least, from
//! a point already on the tree or from anywhere along a line. Where none has the
//! room to be walked a shorter one goes up by **benches**, each terrace a throw
//! over the last and a cliff between ([`stair`]). No two lines cross, whatever
//! their heights, nor lie nearer each other than their slopes have the room for
//! ([`ASIDE`]): the ground of one would cut the other's. And one is laid only
//! where the ground will be its own all along it ([`stands_clear`]).
//!
//! Where no line comes to a point another tree is begun from it, and a tunnel
//! joins the two (**Caverns**).
//!
//! **Ground.** Ground of one height about a line or a point is a **plateau**, its
//! outline straying in the plan ([`strayed`]). A point's is its own as far as it is wide,
//! whatever lies near. Two plateaus meet at a **face**, a
//! straight band about the line midway between their nearest places ([`BAND`]). A
//! plateau stands at its
//! height and down its face toward every lower one, and the ground at a
//! place is the highest standing there: plateaus of one height are one,
//! and an island is blocks of ground, each with an outline of its own,
//! never a hill cut in rings.
//!
//! **The coast.** The shore's outline ends the land and has none of it. Each plateau by it
//! runs on as far as that, and stands down a face there to the sea ([`Coast::foot`]), so
//! high ground falls to the sea in cliffs, and there is a beach only where a low
//! landing or the line to the shore lies by it. Only the sea's bed slopes, down from the
//! outline.
//!
//! **Land.** A plateau stands in low ledges that wander, each a jump
//! tall ([`TREAD`]), so no hollow among them holds a walker, and rolls
//! unstepped along a line and in sloped
//! country, the ledges shrinking into it ([`MELT`]). A face is cut whole
//! into a few slabs ([`FACE`]) from the ledge at its foot
//! to the ledge at its brow, each with a bench before the next
//! ([`LEDGE`]), and sheer where it has room for none. A bench is level, and
//! ends where the wall goes over to benches higher or lower ([`STRETCH`]), so
//! few ring a hill whole. In sloped country a face
//! is as wide as a slope ([`SLOPE`]) and is left to slope where that
//! is walked. In stretches the land has **brows**: every face's edge
//! stands further out than it lies ([`JUT`]), the land beneath it a
//! tile of its own under the slab's where it has the room ([`SPAN`])
//! and rock where it has not. A slab runs on to its face under a higher one
//! too, and none comes out over a line.
//!
//! A point is a **flat**: the ground about it stands level at its height
//! as far as it is wide, its edge wandering, and is one piece. A landing's is bare, for whatever comes to
//! live there, which the world knows nothing of; a crag's holds its
//! boulders, every slot rock at its core and thinning to scattered stones
//! at its edge ([`Island::cover_at`]).
//! So whatever the world holds is a point the solver resolved, come to
//! like any other, and nothing is laid over the solved ground.
//!
//! **Tiles.** The plan is drawn with lines, and a tile is one height. What is drawn
//! thinner than a tile, where terraces, ledges or slabs run out between others, comes
//! to a tile here and to none beside it. So no tile stands by its own place in the plan
//! alone ([`Island::drawn`]): the tiles are grown, each from one beside it
//! ([`Island::grow`]), ground from ground that is walked out of and rock from rock that
//! stands, and what is drawn too thin to be grown on to is not there.
//!
//! **Flights.** A point is joined by a flight as well: glided to from
//! higher ground, with no way up to it. A flight asks as much as it is
//! long, and is taken where that is the least asked, so what is flown to
//! is what stands high over all beside it, a long climb up, with higher
//! ground nearer than that climb is long. Nothing of a point says so and
//! no island is given a number of them: some have many and some none. The
//! low land beside such a point is brought all the way round it as a gap
//! ([`Stand`]), no line crosses that, and the wall over it stands in slabs
//! none can jump ([`WALL`]). One who steps off is in the gap and walks out
//! of it. A flight leaves from the land first met going up from the point
//! as steeply as a glider sinks at the most ([`FLIGHT`]). Whatever the plan
//! had for a point, one that neither a walk nor a throw comes to is flown to
//! from the nearest ground that is come to and overlooks it
//! ([`Island::glided`]).
//!
//! **Caverns.** A point in the rock is a **chamber** ([`Chamber`]): its landing at
//! the middle, a wall about it, and a roof that is the land over it less the rock
//! of a slab ([`THICK`]), and no higher than the chamber is wide enough for.
//! Nothing else is hollow: the rock under a point's open ground goes all the way
//! down. Chambers that meet are one hall ([`Hall`]), with one wall round them all.
//! A hall's floor is ground about its landings and the tunnels that come to them,
//! by the open ground's own rules, with the rock about it for a shore. It is
//! hollow only as far as the land over it lets it be: where that falls away the
//! hall is open at its side.
//!
//! A **tunnel** is looked for from a landing outward ([`Bores`]): the fewest steps
//! through the rock to anything that is not joined to it yet, level ground wherever
//! it comes out on some, another tunnel or a hall. The highest go first, as with the
//! lines ([`Bores::through`]). The same search joins a hall and a point of the open
//! ground no line has the room for, and nothing says to it that it is to wind. It
//! may be cut into the ground of the landings at its ends and no one else's. Over or
//! under another tunnel, itself or a hall it leaves a headroom and rock between, and
//! where their floors are level they meet. Its tiles are tiles of their own in their columns, beneath the ones
//! above, with their headroom and an arch of rock over them.
//!
//! **Water.** A spring is a point too. Its water is poured over the
//! solved tiles, under a roof as in the open, and runs over the lowest
//! ground first, winding where the ground is level ([`WINDS`]), down to
//! the sea, or to the mouth of a way through the rock, where it goes in
//! and is gone: a river in a bed a level deep that falls where the land
//! does. Where no lower ground lies beside
//! it the water stands, a lake as high as its brim, and runs on from
//! there, as it does from wherever a river falls. The land is never cut
//! for it ([`Island::flooded`]). A line a river crosses comes down to a
//! ford through its bed, a walk all the way.
//!
//! **Woods.** The land of some points is wooded: a wood spreads from the
//! point over the ground as far as was drawn for it, and stops at a
//! cliff, at water and at the sand ([`Island::wooded`]). How many are and of
//! what trees is the island's biome's ([`crate::biome`]); nothing says why one
//! point's land is wooded and the next one's open. Ways and flats
//! are clear of trees, so a flat in a wood is a clearing, and open ground
//! holds a tree here and there.
//!
//! **Bouncers.** A line that goes up by benches says where its bouncers stand,
//! one from each bench to the next ([`Island::climbed`]). Past those, where high
//! ground stands near over low and is far to walk to from there, or nothing walks
//! to it at all, a bouncer at the foot of the wall throws a player up to it
//! ([`Island::bounced`]). How far a walk is, is told from the land a few tiles
//! apart and the ways ([`Walks`]), and tiles are read only where a throw is laid.
//! No point is drawn to have one and no island is given a number of them. The
//! halls have them by the same rule, where the roof is clear of the throw. One
//! may throw up to what is flown to, which is then come to either way. Nothing
//! grows on the way one throws.
//!
//! The sea is the ground below zero, with its surface at zero.

use std::cell::{OnceCell, RefCell};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap, HashSet, VecDeque};
use std::f64::consts::PI;
use std::sync::OnceLock;

use common::corner::{parted, Bend};
use common::den::Habitat;
use common::exact::Exact;
use common::grid::{walked, HEADROOM, JUMP};
use common::shaping::Shaping;
use common::{throw, Biome, Content, Cover, HexLattice, Rock, SITES, TILE_SLOTS};

use crate::biome;
use crate::compose::{compose, Character, Composed};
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
pub(crate) const STRAIT: f64 = 24.0;

/// How far the world is bent before it is divided among the seats, and
/// over how many tiles each bend turns: a wide one that takes the cell
/// out of an island's outline and a narrow one for its headlands.
const BEND: [(f64, f64); 2] = [(60.0, 240.0), (18.0, 80.0)];

/// The share of cells that are open sea.
const SEA: f64 = 0.33;

/// How far the ground rolls off the surface through the cloud, in levels
/// either way.
const ROLL: f64 = 0.8;

/// The steepest a line of the tree climbs from end to end, in levels a tile:
/// with slopes of [`WALKED`] between its terraces, a third of it is level. The
/// steepest a tunnel is bored, so each stride of it is a walk from the next. The
/// steepest of either where nothing less comes to a place, a slope nearly all the
/// way. And how long a leg of a switchback runs, in tiles.
const CLIMBS: f64 = 0.42;
const GRADE: f64 = 0.3;
const LEG: f64 = 50.0;

/// How far either side of a line the slope between two of its terraces is whole,
/// fewest and most, and how far past that it closes into the cliff between them,
/// in tiles.
const PASS: [f64; 2] = [3.5, 7.0];
const FAN: f64 = 9.0;

/// How near two lines of the tree come to each other, in tiles: each is as wide as a way.
const ASIDE: f64 = 2.0 * ROAD;

/// How far off its landing a tunnel is looked for, in tiles.
const REACHED: f64 = 220.0;

/// How many shapes [`climb`] makes a way in.
const SHAPES: usize = 14;

/// How far past the flat of the higher of its ends a line may go round that, in
/// tiles.
const ROUND: [f64; 3] = [9.0, 16.0, 24.0];

/// How much longer than its climb asks a way is laid, so no stride of it
/// stands at the grade itself.
const SLACK: f64 = 1.03;

/// How deep the sea floor lies off an island, and how far off its shore.
const DEPTH: f64 = 12.0;
const SHELF: f64 = 26.0;

/// How high the ground stands at the shore: clear of the sea, and no
/// more than a jump over whoever swims in it.
const STRAND: f64 = 1.6;
/// How far in from the shore a line lies level at that height, in tiles.
const LANDS: f64 = 6.0;

/// How far inside the shore a way turns, and how far a line
/// of the tree runs everywhere along it, at the least, in tiles.
const INSHORE: f64 = 8.0;
const INLAND: f64 = ASIDE;
/// How far in from the shore a line comes for each tile it goes from an end that lies on it.
const COMES_IN: f64 = 0.4;

/// How many tiles past the places that draw the shore the island is grown from:
/// past where its outline bends to.
const EDGED: i32 = 12;

/// How many tiles apart it is told whether the ground is open, and how far off a
/// wall stands for it to be, in tiles: further than the tiles lie that are told by
/// one place, and those beside them.
const TOLD: i32 = 3;
const OPENED: f64 = 4.5;

/// How far either side of its line a way is kept clear, and a tunnel is level
/// across, in tiles.
const ROAD: f64 = 2.6;

/// How far past the slope along a line the ledges beside it take to come to
/// their whole height, in tiles.
const SHOULDER: f64 = 4.0;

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
const WANDERS: f64 = 34.0;
const WALKED: f64 = 0.6;

/// How much of the way between two plateaus' sites the face between
/// them is across, and the same in sloped country, where a face is as
/// wide as a slope; and the most tiles either is.
const BAND: f64 = 0.18;
const SLOPE: f64 = 0.7;
const WIDEST: f64 = 12.0;

/// How much further off than the nearest a plateau may lie and still tell in the
/// ground at a place, in tiles: a face stands about the line midway between two, as
/// far to either side as half of it is across and its edge juts, and a place lies no
/// further past that line than half of what the one is further off.
const REACHES: f64 = WIDEST + 2.0 * JUT;

/// How many slabs a face is cut toward: as many as would each stand the power of
/// two nearest that share of the face's height, no shorter than a jump nor
/// taller than [`RISER`] levels, were they of one height. A few tall slabs read as
/// blocks; many short ones read as rings round a hill.
const FACE: f64 = 3.0;
const RISER: f64 = 16.0;

/// The narrowest bench a face keeps between two slabs, in tiles: a face
/// too close for it stands in fewer, and sheer where it has room for none.
const LEDGE: f64 = 3.0;

/// How long a stretch of wall is whose benches lie to one side of an even
/// share of its height, in tiles, about.
const STRETCH: f64 = 45.0;

/// How far a slab's top juts past its foot at the most, in tiles, and how
/// thick it is at its edge, in levels. How wide a stretch of brows is, in
/// tiles: the half of the country the noise stands over nought in.
const JUT: f64 = 6.0;
const THICK: i32 = 3;
const BROWS: f64 = 60.0;

/// How finely the slabs under a brow are looked for, in tiles: a bench
/// may be a good deal narrower than a tile where three plateaus meet.
const NARROW: f64 = 0.25;

/// How far over the land a slab stands, or a way over the floor of a hall, for
/// that to lie open beneath it: a way's room and the rock of the slab.
const SPAN: f64 = APART + THICK as f64;

/// How many levels over a way the land stands, or another way runs,
/// for it to pass beneath: its headroom and the rock over that. How far
/// over its headroom the rock stands at a way's middle.
const APART: f64 = (HEADROOM + 2) as f64;
const ARCH: f64 = 4.0;
/// How near each other two ways in the rock may run that do not pass, in tiles: each
/// is walked along its middle, with a ledge between the two.
const BESIDE: f64 = 4.4;

/// How long a step of a tunnel is, in tiles, and how far apart two rows of its lattice are, in
/// steps: two rows are [`BESIDE`] apart. And how many levels one goes up or down, where it is not
/// level, from one over the sea: no more than [`CLIMBS`] lets it, and so that some step is
/// level with any ground.
const BORE: f64 = 5.2;
const ROW: f64 = 0.866_025_403_784_438_6;
const RISE: f64 = 2.0;
/// How far off what is come to a tunnel may end its last step, in tiles: past where it runs clear
/// of another tunnel ([`BESIDE`]), wherever its lattice has a place there.
const JOINS: f64 = 1.5 * BORE;

/// How far apart the places a way is told by stand along it, in tiles.
const STRIDE: f64 = 10.0;

/// About how many levels apart the terraces stand that a line of the tree
/// climbs by, so a climb is a few broad ones with a slope between each two.
const PLATFORM: f64 = 6.0;

/// How steeply a flight to a point falls, in levels a tile: no more than
/// a glider sinks over the ground it flies whatever its settings are, or
/// what is flown to is out of reach: `common::settings` ranges them so.
pub const FLIGHT: f64 = GRADE;

/// How far over the land a flight passes, in levels: more than the land
/// rolls and its ledges stand off the ground it is cut from.
const OVER: f64 = 2.0;

/// The least a slab of the wall round a point that is flown to stands,
/// and the plateau over whatever lies beside it, in levels: more than is
/// jumped off the tallest boulder.
const WALL: f64 = 6.0;

/// The least the gap round such a point is across, in tiles.
const GAP: f64 = 10.0;

/// How far off its middle the wall of a chamber stands, in tiles, by how wide its
/// landing was drawn; how high the rock stands over the middle of the narrowest and of
/// the widest, in levels, where the land over it leaves the room; and how wide the flat
/// of its landing is, in its own width.
const CHAMBER_WIDE: [f64; 2] = [8.0, 18.0];
const CHAMBER_TALL: [f64; 2] = [12.0, 26.0];
const LEVEL: f64 = 0.5;

/// How far a hall's wall wanders in and out, and over how near a wall of one
/// chamber and of another it runs from the one into the other, in tiles.
const FRAYED: f64 = 2.0;
const BLENT: f64 = 6.0;

/// How far past a cavern's walls the ground over it goes on, in tiles: past all that is the
/// hall's ([`Chamber::holds`]) by the width of a way and as much rock, so one goes down beside it.
const WALLED: f64 = FRAYED + BLENT / 4.0 + 2.0 * ROAD;

/// The share of a tile's slots stone has grown in where a hall is dry and
/// where water drips, over how many tiles the one turns into the other, how
/// much of what grew hangs, and the least air, in levels, it hangs in.
const DRIPS: [f64; 2] = [0.01, 0.2];
const DRIPPING: f64 = 8.0;
const HUNG: f64 = 0.55;
const AIRY: i32 = 9;

/// The least and the most air a pillar stands in, in levels. It is drawn
/// thicker the taller it is: under a low roof it would be a post, and at the
/// most its foot lies over the middles of the tiles beside its own. No two
/// stand within so many tiles, and the floor and the roof run on so far about
/// one, with no wall and no step up over it.
const SPANNED: [i32; 2] = [16, 22];
const LONE: i32 = 10;
const FOOTED: i32 = 2;

/// How many levels into the rock the root of what hangs from a roof goes, and
/// the top of a pillar, at the most.
const ROOTED: i32 = 2;

/// The side of the buckets ways are found by, in tiles.
const BUCKET: f64 = 24.0;

/// How far into a crag every slot is rock, its core, which no one walks
/// into, and how far in its scattered edge begins: one at its middle and
/// nought at its edge.
const CRAG_CORE: f64 = 0.8;
const SCATTER: f64 = 0.08;

/// How near a summit ground lies to be a range's, in tiles, and how high that stands
/// over it, in levels; and how near a river to be a river's, in tiles.
const RANGE: f64 = 70.0;
const RANGED: f64 = 40.0;
const WATERSIDE: f64 = 16.0;

/// The level the heights begin at, to what might den there.
const HIGH: i32 = 30;

/// The share of how far a wood spreads over which it thins to nothing at its
/// edge.
const THINS: f64 = 0.25;

/// How much longer or shorter than itself a step is to a wood spreading,
/// at the most, by a noise that turns over so many tiles, and the
/// shortest one is: so the edge nothing stops is ragged.
const RAGGED: (f64, f64) = (1.1, 26.0);
const SPRY: f64 = 0.35;

/// The share of a tile's sites something grows at where a wood is whole: with half
/// of it trees, three to five tiles, their crowns nearly closing, and a tile in ten
/// too full to enter. What grows is its biome's ([`biome::growth`]).
const GROWN: f64 = 0.4;

/// How far past its middle a trunk's roots want its tile's ground, in
/// tiles: its own width.
const ROOTS: f64 = 0.12;

/// The lowest level anything grows at, over the shore's sand.
const SOIL: i32 = 3;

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

/// How many levels over the tile it is laid for a bouncer throws: as many
/// as are jumped, so its top is nowhere one up there could not come to.
const OVERSHOT: i32 = JUMP as i32;

/// How many tiles one who is thrown is carried ahead each millisecond, at
/// the most a bouncer is laid by: fewer than a player runs, or it comes
/// down short. How many tiles a throw goes over at the most.
pub const CARRIED: f64 = 0.0034;
const THROWN: i32 = 9;

/// How many tiles the ground goes on past where a throw comes to it: more
/// than one who runs on is carried from as low on the way up as it is come
/// to, over the top and down to it again.
const RUNS_ON: i32 = 4;

/// How far apart the places are a walk is told by, in tiles ([`Walks`]).
const PACE: i32 = 4;

/// How far apart the feet of walls are looked at, in tiles: the walk from
/// one is no more than twice this from the walk from the next.
const SPACED: i32 = 12;

/// How far past either of two places a throw between them is looked for, in
/// tiles.
const ACROSS: i32 = 3;

/// How far apart in height two places may stand to be of one ground, in levels:
/// a jump and what rounds to it, and never a bench of a wall.
const ITS: f64 = 2.5;

/// How high a wall is for a bouncer to stand by it only for the walk, at the
/// least, in levels: a lower one is often broken by a ramp narrower than the
/// places are apart, and the walk there is less than is told.
const HIGH_WALL: f64 = 6.0;

/// How far it is from the middle of one bench of a line to the middle of the next at the
/// least, in tiles, and how far the line of the one ends from where the next begins: a
/// bouncer stands between, clear of either.
const BENCH: f64 = 16.0;
const CLIFF: f64 = 12.0;

/// How far it is from bench to bench at the least, in tiles, for a bouncer to stand clear of the
/// cliff between, and how far on from there one has to come down in before the bench turns.
const THROWS: f64 = 7.0;

/// What a cell draws of its own, each from a channel of its hash: where
/// its seat stands, the seed its island's noises take, whether it is
/// open sea, its rock, from each of the next two on a bay's depth
/// and its bearing, and what its island is composed of ([`crate::compose`]).
pub(crate) mod draw {
    pub const SEAT: [u64; 2] = [0, 1];
    pub const SEED: u64 = 2;
    pub const SUNK: u64 = 5;
    pub const BAY_DEEP: u64 = 10;
    pub const BAY_BEARS: u64 = 20;
    /// Its character: its form, its lead, what goes against that and how far each
    /// trait goes; and which way its form is turned, and four to each of its arms.
    pub const FORM: u64 = 30;
    pub const LEAD: u64 = 31;
    pub const SECOND: u64 = 32;
    pub const TURN: u64 = 33;
    pub const LEANS: u64 = 40;
    pub const PARTS: u64 = 50;
    /// How far the wood of each point spreads, by the point's place.
    pub const WOODS: u64 = 1000;
    /// The draws of its cloud's points, from here on.
    pub const POINTS: u64 = 10_000;
    pub const BOULDERS: u64 = 0x626f_756c;
    pub const GROWTH: u64 = 0x6772_6f77;
    pub const DRIPS: u64 = 0x6472_6970;
    pub const PILLARS: u64 = 0x7069_6c6c;
    pub const LINES: u64 = 0x6c69_6e65;
    pub const BIOME: u64 = 0x6269_6f6d;
}

/// What an island's seed is turned by for each noise of its land: the
/// roll of its ground, the edge of its flats, the country that slopes,
/// the wander of its treads, long and short, its brows, where a tread's edge
/// strays to along x and y, how a river winds, a wood's ragged edge, a
/// hall's wall and the slabs its roof hangs in, and where water drips in one.
mod noise {
    pub const ROLL: u64 = 5;
    pub const EDGE: u64 = 6;
    pub const COUNTRY: u64 = 7;
    pub const WANDER: [u64; 2] = [8, 9];
    pub const BROWS: u64 = 11;
    pub const STRAY: [u64; 2] = [12, 13];
    pub const WINDS: u64 = 14;
    pub const RAGGED: u64 = 15;
    pub const HANGS: u64 = 16;
    pub const DRIPS: u64 = 17;
    pub const BENCHES: u64 = 0x6265_6e63_0000;
}

/// What a point of the cloud is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Kind {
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

/// A room in the rock: its landing, at its middle, how far off that its wall
/// stands at the most, in tiles, and how many levels over it the rock, at the
/// most.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chamber {
    pub landing: Point,
    pub wide: f64,
    pub tall: f64,
}

impl Chamber {
    /// The chamber that the landing `p` is.
    fn of(p: &Point) -> Self {
        let wide = p.wide.max(CHAMBER_WIDE[0]);
        let share = (wide - CHAMBER_WIDE[0]) / (CHAMBER_WIDE[1] - CHAMBER_WIDE[0]);
        let tall = CHAMBER_TALL[0] + (CHAMBER_TALL[1] - CHAMBER_TALL[0]) * share;
        Chamber { landing: Point { wide: LEVEL * wide, wood: 0.0, ..*p }, wide, tall }
    }

    /// How far in from its wall a place lies, the wall as it runs before it
    /// wanders: under nought past it.
    fn within(&self, (x, y): (f64, f64)) -> f64 {
        self.wide - FRAYED - (x - self.landing.x).span(y - self.landing.y)
    }

    /// Whether a place lies as near as the wall of its hall may stand.
    fn holds(&self, place: (f64, f64)) -> bool {
        self.within(place) >= -FRAYED - BLENT / 4.0
    }

    /// The height a way passes well under it at, and the lowest one passes over
    /// it, with headroom and rock between that and its landing: under its roof
    /// that is a bridge.
    fn under(&self) -> f64 {
        self.landing.z - APART
    }

    fn over(&self) -> f64 {
        self.landing.z + (HEADROOM + THICK) as f64
    }

    /// Whether two are one hall: no wall stands between them, nor the headroom
    /// over the floor of the one and rock under that of the other.
    fn meets(&self, other: &Chamber) -> bool {
        let apart = (self.landing.x - other.landing.x).span(self.landing.y - other.landing.y);
        apart < self.wide + other.wide + 1.0 && (self.landing.z - other.landing.z).abs() < (HEADROOM + THICK) as f64
    }
}

/// What an island is solved from, and all it is solved from: the cell it
/// is seated in and the tile its seat stands on, the seed its noises
/// take, its biome, its points, those drawn high before the rest, the
/// outline of its shore counted anticlockwise, how much further than elsewhere
/// its country slopes and its ledges jut, as what is added to the noise of each,
/// what its bouncers are laid by, and how far under the ground over it a landing is in the
/// rock. What it is drawn from is [`crate::compose`]'s. The server holds an island's cloud and sends it; whoever holds
/// the cloud solves the same island.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Cloud {
    pub cell: CellId,
    pub centre: (i32, i32),
    pub seed: u64,
    pub biome: Biome,
    pub points: Vec<Point>,
    pub shore: Vec<(f64, f64)>,
    pub slopes: f64,
    pub juts: f64,
    /// What its bouncers are laid by.
    pub bounds: throw::Bounds,
    /// What it was drawn by, the least rock over a cavern among it, which the solver reads.
    pub shaping: Shaping,
}

/// A place the ground runs through at a height, and whether the plateau
/// about it is flown to, a wall all round.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Site {
    x: f64,
    y: f64,
    z: f64,
    walled: bool,
}

impl Site {
    fn at((x, y, z): (f64, f64, f64)) -> Self {
        Site { x, y, z, walled: false }
    }
}

/// What a stretch of ground lies about, and takes its height from: a point, or a
/// leg of a line of the tree.
struct Run {
    from: Site,
    to: Site,
    /// How far about it the ground is its own, whatever lies near: as far as a point is
    /// wide, and nothing about a line.
    wide: f64,
    /// Whether it is of the tree, and so walked along.
    tree: bool,
    slope: Option<Slope>,
}

/// The slope a leg is part of, from one terrace of its line to the next: how far
/// along the slope the leg starts, how long the slope is, the heights it runs
/// between, and how far off the line it is whole.
#[derive(Clone, Copy)]
struct Slope {
    gone: f64,
    whole: f64,
    from: f64,
    to: f64,
    pass: f64,
}

impl Slope {
    /// The height `on` tiles along it, `far` off its line: a slope to walk by the
    /// line, and further off closing into the cliff between the two terraces.
    fn at(&self, on: f64, far: f64) -> f64 {
        let across = self.whole * (1.0 - smoothstep((far - self.pass) / FAN));
        self.from + (self.to - self.from) * (0.5 + (on - self.whole / 2.0) / across.max(1e-9)).clamp(0.0, 1.0)
    }
}

/// A plateau by a place: the spot of its own ground the place lies nearest, the
/// height there, how far off it is, whether a wall stands round it, whether
/// it is of the tree and a line of it, and which of the ground's runs it is.
#[derive(Clone, Copy)]
struct Stood {
    x: f64,
    y: f64,
    z: f64,
    far: f64,
    walled: bool,
    tree: bool,
    line: bool,
    run: u32,
}

/// The plateaus by a place, the nearest first, and the coast where that is near.
struct By {
    stood: Vec<Stood>,
    coast: Option<Coast>,
}

impl std::ops::Deref for By {
    type Target = [Stood];

    fn deref(&self) -> &[Stood] {
        &self.stood
    }
}

impl By {
    /// Whether the place lies past the coast, or past all that is read.
    fn off(&self) -> bool {
        self.coast.as_ref().map_or(self.stood.is_empty(), |coast| coast.inside < 0.0)
    }

    /// The height of the sea's bed there.
    fn bed(&self) -> f64 {
        self.coast.as_ref().map_or(-DEPTH, Coast::bed)
    }

    /// What lies lower than the plateau `brow`, which stands down a face to each: the
    /// lower plateaus, and the sea.
    fn feet<'a>(&'a self, brow: &'a Stood) -> impl Iterator<Item = Stood> + 'a {
        self.stood.iter().filter(|foot| foot.z < brow.z).copied().chain(self.coast.iter().map(|coast| coast.foot(brow)))
    }
}

/// The coast by a place: the place, how far inside it that lies, in tiles, less than
/// nought off it, and the way inward there.
struct Coast {
    place: (f64, f64),
    inside: f64,
    inward: (f64, f64),
}

impl Coast {
    /// The height of the sea's bed: it falls away from the coast.
    fn bed(&self) -> f64 {
        DEPTH * (self.inside / SHELF).clamp(-1.0, 0.0)
    }

    /// The sea, to the plateau `brow`: as far past the coast as that lies inside it. The
    /// line midway between two plateaus is where their face stands, and so this one's
    /// stands on the coast, and the land runs whole as far as that.
    fn foot(&self, brow: &Stood) -> Stood {
        let (ux, uy) = self.inward;
        let off = (self.inside + (brow.x - self.place.0) * ux + (brow.y - self.place.1) * uy).max(0.5);
        let far = (brow.far * brow.far + 4.0 * off * self.inside).max(0.0).sqrt();
        Stood { x: brow.x - 2.0 * off * ux, y: brow.y - 2.0 * off * uy, z: self.bed(), far, walled: false, tree: false, line: false, run: u32::MAX }
    }
}

/// The land at a place: its height, whether a line of the tree runs over it, and
/// the slabs that stand open over it ([`Island::land`]).
struct Land {
    height: f64,
    walked: bool,
    slabs: Vec<(f64, f64)>,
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
    /// The tiles under it, highest first: the land under a brow, the slabs of
    /// the brow under its highest, and the floors of the halls and tunnels
    /// beneath.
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
    /// Whether it is a tunnel's or a hall's in the rock, which water ends at,
    /// and not land with the air under a brow over it.
    pub bored: bool,
}

impl Column {
    /// Its tiles, highest first, as if the first had a roof no level
    /// comes to.
    fn tiles(&self) -> impl Iterator<Item = Floor> + '_ {
        std::iter::once(Floor { spot: self.top, roof: i32::MAX, lid: f64::INFINITY, bored: false }).chain(self.under.iter().copied())
    }

    /// Whether rock stands in it at the level `z`, and no air.
    fn rock(&self, z: i32) -> bool {
        z <= self.top.level && !self.under.iter().any(|floor| (floor.spot.level + 1..=floor.roof).contains(&z))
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
pub(crate) struct Near {
    pub x: f64,
    pub y: f64,
}

fn drawn(cell: CellId, seed: u64, channel: u64) -> f64 {
    hash_channel_f64(cell.0 as i64, cell.1 as i64, seed ^ 0x6973_6c65, channel)
}

/// The character of the island in `cell`, sea or land.
pub fn character(cell: CellId, seed: u64) -> Character {
    Character::of(cell, &|channel| drawn(cell, seed, channel))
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

/// Ground resolved through sites: what its plateaus stand about, the shore round it, how
/// far each turn of that lies from each of them, and what a place in each bucket of it may
/// lie near.
struct Ground {
    runs: Vec<Run>,
    shore: Shore,
    past: Vec<Vec<(f64, u32)>>,
    plots: HashMap<(i32, i32), Plot>,
}

/// What a place in a bucket of the ground may lie near: the runs, and whether each is seen
/// from there ([`Shore::sees`]), the turns of the shore that are, where one is not, and
/// whether the coast lies near or the sea.
struct Plot {
    near: Vec<(u32, Sight)>,
    turns: Vec<u32>,
    coast: bool,
}

/// Whether a run is seen from all of a bucket, from none of it or from some.
#[derive(Clone, Copy, PartialEq)]
enum Sight {
    All,
    None,
    Some,
}

/// The outline the sea lies past, nothing about a hall, and the turns of it that a way over
/// the land goes round by, a little inside it.
struct Shore {
    outline: Vec<(f64, f64)>,
    turns: Vec<(f64, f64)>,
}

/// How far inside the shore one looks from, and a way goes round a turn of it, in tiles.
const ROUNDS: f64 = 0.5;

impl Shore {
    fn of(outline: &[(f64, f64)]) -> Self {
        let count = outline.len();
        let turns = (0..count).filter_map(|k| {
            let (before, at, after) = (outline[(k + count - 1) % count], outline[k], outline[(k + 1) % count]);
            let left = |a: (f64, f64), b: (f64, f64)| {
                let far = (b.0 - a.0).span(b.1 - a.1).max(1e-9);
                ((a.1 - b.1) / far, (b.0 - a.0) / far)
            };
            let (one, other) = (left(before, at), left(at, after));
            let (x, y) = (one.0 + other.0, one.1 + other.1);
            let far = x.span(y).max(1e-9);
            (side(after, before, at) < 0.0).then_some((at.0 + ROUNDS * x / far, at.1 + ROUNDS * y / far))
        });
        Shore { turns: turns.collect(), outline: outline.to_vec() }
    }

    /// Whether no sea lies between a place of the land and as near as this looks to another,
    /// which may stand on the outline itself, as the line to the shore ends there.
    fn sees(&self, a: (f64, f64), b: (f64, f64)) -> bool {
        let far = (a.0 - b.0).span(a.1 - b.1);
        let short = (ROUNDS / far.max(ROUNDS)).min(1.0);
        let b = (b.0 + (a.0 - b.0) * short, b.1 + (a.1 - b.1) * short);
        (0..self.outline.len()).all(|k| crossing(a, b, self.outline[k], self.outline[(k + 1) % self.outline.len()]).is_none())
    }

    /// Where one looks from at a place that lies so far `inside`: from the land nearest it,
    /// off the coast.
    fn eye(&self, (x, y): (f64, f64), inside: f64, (ux, uy): (f64, f64)) -> (f64, f64) {
        let short = (ROUNDS - inside).max(0.0);
        (x + ux * short, y + uy * short)
    }
}

/// A place and a height.
type At = (f64, f64, f64);

/// The way the `k`th of `count` bearings round a place points.
fn bearing(k: usize, count: usize) -> (f64, f64) {
    let turn = 2.0 * PI * k as f64 / count as f64;
    (turn.cosine(), turn.sine())
}

/// What ground the points of a cloud have, each by its place among them.
///
/// First those that ask for some of each other's ground near one height are made one: the lowest
/// keeps its place and its height, and has as much ground as both ask for. So of those that are
/// left no two ask for the same ground but one far under the other. Where that has its middle in
/// the rock it is a cavern, all of it, with the room over it that those it was made of stood in,
/// and the open ground over it goes on to past its walls, or that rock would stand on nothing.
/// Any other has what no higher one lies over.
struct Claims {
    /// The points as they were given, each as wide as it came to be, and the same where they lie
    /// in the plan.
    given: Vec<Point>,
    points: Vec<Point>,
    /// The ground each has past its own: about which other, and how wide.
    more: Vec<Vec<(usize, f64)>>,
    /// Those that are left, the highest first, and those that were made one with them.
    keeps: Vec<usize>,
    left: Vec<Point>,
}

impl Claims {
    fn of(cloud: &Cloud) -> Self {
        let rock = f64::from(cloud.shaping.rock);
        let points: Vec<Point> = cloud.points.iter().map(|p| placed(p, cloud.seed)).collect();
        let mut keeps: Vec<usize> = (0..points.len()).collect();
        keeps.sort_by(|&a, &b| points[b].z.total_cmp(&points[a].z));
        let mut claims = Claims { given: cloud.points.clone(), more: vec![Vec::new(); points.len()], points, keeps, left: Vec::new() };
        loop {
            let pairs = |count: usize| (0..count).rev().flat_map(|k| (0..k).rev().map(move |i| (i, k)));
            let one = |&(i, k): &(usize, usize)| {
                let (high, low) = (claims.keeps[i], claims.keeps[k]);
                claims.points[high].z - claims.points[low].z < rock && claims.meet(high, low)
            };
            if let Some((i, k)) = pairs(claims.keeps.len()).find(one) {
                let (one, other) = (claims.keeps[k], claims.keeps.remove(i));
                claims.widen(one, claims.points[one].wide.span(claims.points[other].wide));
                let more = std::mem::take(&mut claims.more[other]);
                claims.more[one].extend(more);
                claims.left.push(cloud.points[other]);
                continue;
            }
            // The lowest open ground over the middle of each in the rock, short of its walls.
            let short = |&i: &usize| {
                let j = claims.keeps.iter().copied().rev().find(|&j| claims.points[j].z > claims.points[i].z && claims.lies(i, j) && !claims.covered(j))?;
                let Point { x, y, wide, .. } = claims.points[i];
                let past = wide + WALLED;
                claims.circles(j).all(|circle| (circle.x - x).span(circle.y - y) + past > circle.wide + 0.01).then_some((i, j, past))
            };
            let Some((i, j, past)) = claims.keeps.iter().find_map(short) else { break };
            claims.more[j].retain(|more| more.0 != i);
            claims.more[j].push((i, past));
        }
        claims
    }

    fn widen(&mut self, i: usize, wide: f64) {
        (self.given[i].wide, self.points[i].wide) = (wide, wide);
    }

    /// All the ground of one in the plan, its own first.
    fn circles(&self, i: usize) -> impl Iterator<Item = Point> + '_ {
        let z = self.points[i].z;
        std::iter::once(self.points[i]).chain(self.more[i].iter().map(move |&(m, wide)| Point { z, wide, ..self.points[m] }))
    }

    /// How far from its middle one has ground.
    fn reach(&self, i: usize) -> f64 {
        let p = &self.points[i];
        self.circles(i).map(|circle| (circle.x - p.x).span(circle.y - p.y) + circle.wide).fold(0.0, f64::max)
    }

    /// Whether two ask for some of the same ground.
    fn meet(&self, i: usize, j: usize) -> bool {
        self.circles(i).any(|a| self.circles(j).any(|b| (a.x - b.x).span(a.y - b.y) < a.wide + b.wide))
    }

    /// Whether the middle of `i` lies on ground of `j`, or nearer that than a way is wide.
    fn lies(&self, i: usize, j: usize) -> bool {
        let p = &self.points[i];
        self.circles(j).any(|circle| (circle.x - p.x).span(circle.y - p.y) < circle.wide + ROAD)
    }

    /// Whether one's middle is under another's ground: all of it is in the rock then and is come
    /// to through that, and any other has open ground, and is come to over that.
    fn covered(&self, i: usize) -> bool {
        self.keeps.iter().any(|&j| self.points[j].z > self.points[i].z && self.lies(i, j))
    }
}

/// How a point not on the tree may be joined to it: by a line to
/// where it stands, by a line of benches there at least so long, or by a flight to one
/// of those that may be flown to.
#[derive(Clone, Copy)]
enum Join {
    Way(At),
    Throws(At, f64),
    Flight(usize),
}

/// What joins a point to the tree: a line, or a flight.
enum Laid {
    Way(Vec<At>),
    Flight(usize),
}

/// A point that may be flown to, and how far off it the middle of the gap round
/// it runs. The land in the gap is brought all the way round it, as low as the
/// lowest that comes to it, so whoever steps off the point walks out of it.
struct Stand {
    point: usize,
    out: f64,
}

/// How far off a point the middle of the gap round it runs: its plateau
/// ends midway there from the edge of its ground.
fn gap(p: &Point) -> f64 {
    p.wide + GAP
}

impl Stand {
    /// How the `i`th point stands to be flown to on `ground`, that of `grounds` alone, each by
    /// whose it is: `p`, as wide as all of its own reaches. None where no land beside it lies
    /// low enough, or another point stands in the gap. A spring's is
    /// always walked to: its water would run down the wall.
    fn of(grounds: &[(usize, Point)], i: usize, p: &Point, ground: &Ground) -> Option<Self> {
        if p.kind == Kind::Spring {
            return None;
        }
        let out = gap(p);
        let foot = Self::round(p, out).into_iter().map(|(x, y)| ground.at(x, y)).filter(|&z| z >= STRAND).fold(f64::INFINITY, f64::min);
        let free = grounds.iter().filter(|(whose, _)| *whose != grounds[i].0).all(|(_, other)| {
            let between = if other.z > p.z - WALL { GAP } else { 0.0 };
            (p.x - other.x).span(p.y - other.y) >= out + other.wide + between
        });
        (free && foot <= p.z - WALL - TREAD).then_some(Stand { point: i, out })
    }

    /// The places round `p` at `out` tiles, the first again at the end.
    fn round(p: &Point, out: f64) -> Vec<(f64, f64)> {
        let count = (2.0 * PI * out / STRIDE).round() as usize;
        (0..=count).map(|k| bearing(k % count, count)).map(|(ux, uy)| (p.x + ux * out, p.y + uy * out)).collect()
    }

    /// The land in the gap round the point `p` this is of, on the finished
    /// `ground` about it: at the height of the lowest that comes to the gap from
    /// outside, and none where the land lies that low already or the point does not
    /// stand a wall over it.
    fn gap(&self, p: &Point, ground: &Ground) -> Vec<Run> {
        let low = |(x, y): (f64, f64)| ground.at(x, y);
        let foot = Self::round(p, self.out + ROAD + SHOULDER).into_iter().map(low).filter(|&z| z >= STRAND).fold(f64::INFINITY, f64::min);
        if foot > p.z - WALL {
            return Vec::new();
        }
        let round = Self::round(p, self.out);
        round.windows(2).filter(|leg| leg.iter().any(|&at| low(at) > foot + 1.0)).map(|leg| Run { tree: false, ..Run::level(leg[0], leg[1], foot) }).collect()
    }

    /// Whether `line` keeps off the point `p` this is of, and off the gap
    /// round it, which it would cut in two.
    fn clear(&self, p: &Point, line: &[At]) -> bool {
        line.windows(2).all(|leg| off_leg((p.x, p.y), flat(leg[0]), flat(leg[1])).0 > self.out + ROAD + SHOULDER)
    }
}

/// How wide a bucket of the ground's plateaus is, in tiles.
const PLOT: f64 = 8.0;

impl Ground {
    /// The ground about `runs` inside an `outline`, to be read as far as `past` tiles past
    /// the last of either.
    fn of(runs: Vec<Run>, outline: &[(f64, f64)], past: f64) -> Self {
        let span = |of: fn((f64, f64)) -> f64| {
            let ends = runs.iter().flat_map(|run| [(run.from, run.wide), (run.to, run.wide)]).map(|(site, wide)| (of((site.x, site.y)), wide)).chain(outline.iter().map(|&at| (of(at), 0.0)));
            let (low, high) = ends.fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), (at, wide)| (low.min(at - wide), high.max(at + wide)));
            ((low - past) / PLOT).floor() as i32..=((high + past) / PLOT).floor() as i32
        };
        let (wide, deep) = (span(|at| at.0), span(|at| at.1));
        let shore = Shore::of(outline);
        let mut ground = Ground { past: Self::past(&runs, &shore), runs, shore, plots: HashMap::new() };
        for (bx, by) in wide.flat_map(|bx| deep.clone().map(move |by| (bx, by))) {
            let plot = ground.plot(((bx as f64 + 0.5) * PLOT, (by as f64 + 0.5) * PLOT));
            ground.plots.insert((bx, by), plot);
        }
        ground
    }

    /// How far each of `runs` lies from each turn of the `shore` over the land, and the last
    /// turn on the way there.
    fn past(runs: &[Run], shore: &Shore) -> Vec<Vec<(f64, u32)>> {
        let turns = &shore.turns;
        let mut past: Vec<Vec<(f64, u32)>> = turns.iter().enumerate().map(|(t, &at)| runs.iter().map(|run| {
            let stood = run.by(at.0, at.1);
            (if shore.sees(at, (stood.x, stood.y)) { stood.far } else { f64::INFINITY }, t as u32)
        }).collect()).collect();
        // From turn to turn, the nearest first.
        let steps: Vec<Vec<f64>> = turns.iter().map(|&a| turns.iter().map(|&b| if shore.sees(a, b) { (a.0 - b.0).span(a.1 - b.1) } else { f64::INFINITY }).collect()).collect();
        for run in 0..runs.len() {
            let mut left: Vec<usize> = (0..turns.len()).collect();
            while let Some(next) = (0..left.len()).min_by(|&a, &b| past[left[a]][run].0.total_cmp(&past[left[b]][run].0)) {
                let turn = left.swap_remove(next);
                let (gone, last) = past[turn][run];
                for &other in &left {
                    let far = gone + steps[turn][other];
                    if far < past[other][run].0 {
                        past[other][run] = (far, last);
                    }
                }
            }
        }
        past
    }

    /// What the places of the bucket about `centre` may lie near.
    fn plot(&self, centre: (f64, f64)) -> Plot {
        // A place in a bucket lies within half across it of its centre.
        let half = PLOT * std::f64::consts::FRAC_1_SQRT_2;
        let bare = self.shore.outline.is_empty();
        let eye = |place: (f64, f64)| {
            let (inside, inward) = shored(&self.shore.outline, place);
            (inside, self.shore.eye(place, inside, inward))
        };
        let (inside, own) = if bare { (f64::INFINITY, centre) } else { eye(centre) };
        if inside < -(half + REACHES) {
            return Plot { near: Vec::new(), turns: Vec::new(), coast: true };
        }
        let mut runs: Vec<(u32, Stood)> = self.runs.iter().map(|run| run.by(centre.0, centre.1)).enumerate().map(|(k, stood)| (k as u32, stood)).collect();
        runs.sort_by(|a, b| a.1.far.total_cmp(&b.1.far));
        // The land is clear as far as it is to the coast, whichever way.
        let turns: OnceCell<Vec<u32>> = OnceCell::new();
        let seen = |from: (f64, f64)| (0..self.shore.turns.len() as u32).filter(|&t| self.shore.sees(from, self.shore.turns[t as usize])).collect::<Vec<u32>>();
        let (mut near, mut nearest) = (Vec::<(u32, f64, f64)>::new(), f64::INFINITY);
        for (k, stood) in &runs {
            if stood.far > nearest + 2.0 * half + REACHES {
                break;
            }
            let far = if stood.far <= inside || self.sees(own, &self.runs[*k as usize]) { stood.far } else { self.round(*k, centre, turns.get_or_init(|| seen(own))).map_or(stood.far, |(far, _)| far) };
            nearest = nearest.min(far);
            near.push((*k, stood.far, far));
        }
        near.retain(|&(.., far)| far <= nearest + 2.0 * half + REACHES);
        let corners: OnceCell<[((f64, f64), (f64, f64)); 5]> = OnceCell::new();
        let eyes = || corners.get_or_init(|| [(0.0, 0.0), (-0.5, -0.5), (0.5, -0.5), (-0.5, 0.5), (0.5, 0.5)].map(|(x, y)| (centre.0 + x * PLOT, centre.1 + y * PLOT)).map(|place| (place, eye(place).1)));
        let near: Vec<(u32, Sight)> = near.into_iter().map(|(k, straight, _)| {
            if straight + 2.0 * half <= inside {
                return (k, Sight::All);
            }
            let from = eyes().iter().filter(|&&(_, eye)| self.sees(eye, &self.runs[k as usize])).count();
            (k, match from { 5 => Sight::All, 0 => Sight::None, _ => Sight::Some })
        }).collect();
        let turns = if near.iter().all(|&(_, sight)| sight == Sight::All) { Vec::new() } else {
            (0..self.shore.turns.len() as u32).filter(|&t| eyes().iter().any(|&(_, eye)| self.shore.sees(eye, self.shore.turns[t as usize]))).collect()
        };
        Plot { near, turns, coast: inside < half + REACHES }
    }

    /// Whether a run is seen over the land from `eye`, by what of it lies nearest there: to a place
    /// past the coast, what is nearest of ground that goes on past it lies out there too, and
    /// nothing there is seen.
    fn sees(&self, eye: (f64, f64), run: &Run) -> bool {
        let stood = run.by(eye.0, eye.1);
        self.shore.sees(eye, (stood.x, stood.y))
    }

    /// How far the run `k` lies from a place round the shore, by the nearest of the `turns`
    /// seen from there, and that one.
    fn round(&self, k: u32, (x, y): (f64, f64), turns: &[u32]) -> Option<(f64, u32)> {
        let far = |t: u32| {
            let (tx, ty) = self.shore.turns[t as usize];
            (x - tx).span(y - ty) + self.past[t as usize][k as usize].0
        };
        turns.iter().map(|&t| (far(t), t)).min_by(|a, b| a.0.total_cmp(&b.0)).filter(|(far, _)| far.is_finite())
    }

    /// The plateaus by a place, nearest first: every one whose face the
    /// place may be on, or that may stand between it and one. How near one lies is told over
    /// the land: past a bay it is as far off as the way round that, and lies toward the turn
    /// that goes by. None past where
    /// it is read, where the sea's floor lies level.
    fn by(&self, x: f64, y: f64) -> By {
        let Some(plot) = self.plots.get(&((x / PLOT).floor() as i32, (y / PLOT).floor() as i32)) else { return By { stood: Vec::new(), coast: None } };
        let told = |(inside, inward): (f64, (f64, f64))| Coast { place: (x, y), inside, inward };
        let coast = plot.coast.then(|| told(shored(&self.shore.outline, (x, y))));
        let eye = OnceCell::new();
        let eye = || *eye.get_or_init(|| coast.as_ref().map_or((x, y), |coast| self.shore.eye((x, y), coast.inside, coast.inward)));
        let turns: OnceCell<Vec<u32>> = OnceCell::new();
        let turns = || turns.get_or_init(|| plot.turns.iter().copied().filter(|&t| self.shore.sees(eye(), self.shore.turns[t as usize])).collect());
        let mut stood: Vec<Stood> = plot.near.iter().map(|&(k, sight)| {
            let run = &self.runs[k as usize];
            let straight = run.by(x, y);
            let seen = match sight {
                Sight::All => true,
                Sight::None => false,
                Sight::Some => self.sees(eye(), run),
            };
            let round = if seen { None } else { self.round(k, (x, y), turns()) };
            let stood = round.map_or(straight, |(far, t)| {
                let ((tx, ty), last) = (self.shore.turns[t as usize], self.shore.turns[self.past[t as usize][k as usize].1 as usize]);
                let off = (tx - x).span(ty - y).max(1e-9);
                Stood { x: x + (tx - x) * far / off, y: y + (ty - y) * far / off, far, ..run.from(last, far) }
            });
            Stood { run: k, ..stood }
        }).collect();
        let reach = stood.iter().map(|stood| stood.far).fold(f64::INFINITY, f64::min) + REACHES;
        stood.retain(|stood| stood.far <= reach);
        stood.sort_by(|a, b| a.far.total_cmp(&b.far).then(b.z.total_cmp(&a.z)));
        By { stood, coast }
    }

    /// Where a flight to `to` may leave the ground, on the line from there to over `from`, the
    /// nearest first: wherever the land stands high enough to glide down from, a clear height
    /// over all between. Whoever comes in high lets go over the place.
    ///
    /// The line is straight in the world, and the ground read under it where that lies in the
    /// plan ([`strayed`]).
    fn launches(&self, to: At, from: (f64, f64), seed: u64) -> impl Iterator<Item = At> + '_ {
        let far = (from.0 - to.0).span(from.1 - to.1);
        let mut high = to.2 + OVER;
        (1..=(far + GAP).ceil() as usize).filter_map(move |out| {
            high += FLIGHT;
            let (x, y) = (to.0 + (from.0 - to.0) * out as f64 / far, to.1 + (from.1 - to.1) * out as f64 / far);
            let (px, py) = strayed((x, y), seed);
            let ground = self.at(px, py);
            let leaves = (ground >= high && out as f64 >= GAP).then_some((x, y, ground));
            high = high.max(if ground > to.2 + OVER { ground + OVER } else { high });
            leaves
        })
    }

    /// The height of the ground through the cloud at a place, its faces
    /// run smooth from foot to brow.
    fn at(&self, x: f64, y: f64) -> f64 {
        lain(&self.by(x, y))
    }
}

/// The height of the ground at a place among the plateaus `by` it, its faces run
/// smooth from foot to brow.
fn lain(by: &By) -> f64 {
    leant(by, 0.0)
}

/// The same, with every face's edge `out` further than it lies.
fn leant(by: &By, out: f64) -> f64 {
    stands(by, out, |plain| High { stands: plain, plain }, |brow, foot| Face::between(brow, foot, 1.0).come(out)).stands
}

/// The height of what stands at a place however its faces are cut, in slabs with benches and air
/// under their brows: where a face is, no more than the ground at its foot.
fn solid(by: &By) -> f64 {
    stands(by, 0.0, |plain| High { stands: plain, plain }, |brow, foot| Face::between(brow, foot, 1.0).come(0.0).floor()).stands
}

/// Whether any of a face or a brow may stand over a place, among the plateaus `by` it, where the
/// ground is `land`: the furthest one comes out there reaches it.
fn browed(by: &By, land: f64) -> bool {
    leant(by, juts(by).clamp(0.0, JUT)) > land + 1.0
}

/// How far out a brow may stand by the tree: none does over a line or the slopes along it.
fn juts(by: &[Stood]) -> f64 {
    (off_tree(by) - PASS[1]) / 2.0
}

/// How far off the nearest line of the tree a place lies, among the plateaus
/// `by` it, the nearest first.
fn off_line(by: &[Stood]) -> f64 {
    by.iter().find(|stood| stood.line).map_or(f64::INFINITY, |stood| stood.far)
}

/// How far off the nearest of all the tree it lies, its lines and the ground of its points.
fn off_tree(by: &[Stood]) -> f64 {
    by.iter().find(|stood| stood.tree).map_or(f64::INFINITY, |stood| stood.far)
}

impl Run {
    /// The run from one site to another, sloping evenly between their heights.
    fn between(from: Site, to: Site) -> Self {
        Run { from, to, wide: 0.0, tree: false, slope: None }
    }

    /// The ground of the point `p`, all it asks for.
    fn about(p: &Point) -> Self {
        Run { wide: p.wide, ..Run::level((p.x, p.y), (p.x, p.y), p.z) }
    }

    /// A leg of the tree, level at `z`.
    fn level(from: (f64, f64), to: (f64, f64), z: f64) -> Self {
        Run { tree: true, ..Run::between(Site::at((from.0, from.1, z)), Site::at((to.0, to.1, z))) }
    }

    /// The heights it lies between within `about` tiles of a place, along it and as
    /// it closes into a cliff.
    fn between_about(&self, (x, y): (f64, f64), about: f64) -> [f64; 2] {
        let (dx, dy) = (self.to.x - self.from.x, self.to.y - self.from.y);
        let long = dx.span(dy).max(1e-9);
        let on = ((x - self.from.x) * dx + (y - self.from.y) * dy) / long;
        let ends = [on - about, on + about].map(|on| on.clamp(0.0, long));
        let far = off_leg((x, y), (self.from.x, self.from.y), (self.to.x, self.to.y)).0 + about;
        let [a, b] = ends.map(|on| match self.slope {
            Some(slope) => slope.at(slope.gone + on, far),
            None => self.from.z + (self.to.z - self.from.z) * on / long,
        });
        [a.min(b), a.max(b)]
    }

    /// The plateau of this run by a place.
    fn by(&self, x: f64, y: f64) -> Stood {
        self.told((x, y), None)
    }

    /// The same, as it is told to a place so `far` off it that comes to it by `turn`.
    fn from(&self, turn: (f64, f64), far: f64) -> Stood {
        self.told(turn, Some(far))
    }

    fn told(&self, (x, y): (f64, f64), round: Option<f64>) -> Stood {
        let (dx, dy) = (self.to.x - self.from.x, self.to.y - self.from.y);
        let along = (((x - self.from.x) * dx + (y - self.from.y) * dy) / (dx * dx + dy * dy).max(1e-12)).clamp(0.0, 1.0);
        let (sx, sy) = (self.from.x + dx * along, self.from.y + dy * along);
        let off = (x - sx).span(y - sy);
        let far = (off - self.wide).max(0.0);
        let (sx, sy) = if self.wide > 0.0 && off > 0.0 { (x + (sx - x) * far / off, y + (sy - y) * far / off) } else { (sx, sy) };
        let z = self.slope.map_or(self.from.z + (self.to.z - self.from.z) * along, |slope| slope.at(slope.gone + along * dx.span(dy), round.unwrap_or(far)));
        Stood { x: sx, y: sy, z, far, walled: self.from.walled, tree: self.tree, line: self.tree && (dx, dy) != (0.0, 0.0), run: 0 }
    }
}

/// The face between two plateaus: how far across it is from edge to
/// edge, in tiles, the most slabs it has the room for, how far it is cut
/// into slabs, nought a slope and one a face, and how far up it from the
/// line midway between the two a place lies, in tiles.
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
    /// plateau is lost at its own site. The wall round a plateau that is
    /// flown to slopes nowhere, and has room for no more slabs than stand
    /// higher than is jumped.
    fn between(brow: &Stood, foot: &Stood, risen: f64) -> Self {
        let apart = (brow.x - foot.x).span(brow.y - foot.y).max(1e-9);
        let (close, most) = ((BAND * apart).min(WIDEST), (SLOPE * apart).min(WIDEST));
        let (fall, ledges) = (brow.z - foot.z, (close / LEDGE).floor());
        let (room, cut) = match brow.walled {
            true => (ledges.min((fall / WALL).floor()), 1.0),
            false => (ledges, risen.max((fall / most - WALKED) / MELT + 1.0).clamp(0.0, 1.0)),
        };
        Face { across: close + (most - close) * (1.0 - cut), room: room.max(1.0), cut, up: up(brow, foot, apart) }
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

/// A height the land stands at, and what it would be with no ledge cut in the
/// plateaus and no roll to them: one height over all of a slab, however its
/// ledges wander.
#[derive(Clone, Copy)]
struct High {
    stands: f64,
    plain: f64,
}

impl High {
    fn max(self, other: High) -> High {
        if other.stands > self.stands { other } else { self }
    }
}

/// The height a place stands at among the plateaus `by` it, each at the
/// `height` given for its own. `share` is how far the place has come up
/// the face from a lower plateau to a higher, nought at its foot and one
/// at its brow, its edges no more than `out` tiles further down it than
/// they lie. Each plateau stands at its height and down its face
/// toward every lower one and the sea, and the ground is the highest standing at the
/// place: so plateaus of one height are one, and where three meet the
/// ground is one height whichever the place is nearest. The sea's bed
/// where there is none.
fn stands(by: &By, out: f64, height: impl Fn(f64) -> High, share: impl Fn(&Stood, &Stood) -> f64) -> High {
    let sea = High { stands: by.bed(), plain: by.bed() };
    by.iter().fold(sea, |ground, brow| ground.max(stood(brow, by, ground, out, &height, &share)))
}

/// The height the plateau `brow` alone stands at, at the place, as [`stands`]
/// has it: down its faces toward every lower one `by` there. No more is asked
/// once it is no higher than `ground`. Where two each have the place for their own the
/// higher has it.
fn stood(brow: &Stood, by: &By, ground: High, out: f64, height: impl Fn(f64) -> High, share: impl Fn(&Stood, &Stood) -> f64) -> High {
    let top = height(brow.z);
    let mut stood = top;
    for foot in by.feet(brow) {
        if stood.stands <= ground.stands {
            break;
        }
        // No face is wider than this: past it, whichever way its edges are moved, the
        // nearer has all.
        let apart = (brow.x - foot.x).span(brow.y - foot.y).max(1e-9);
        // The coast ends all ground, whatever asks for more.
        let sea = by.coast.as_ref().filter(|_| foot.run == u32::MAX);
        let up = sea.map_or_else(|| up(brow, &foot, apart), |coast| coast.inside);
        let come = if sea.is_none() && brow.far <= 0.0 && foot.far <= 0.0 {
            f64::from(out >= 0.0)
        } else if 2.0 * (up.abs() - out.abs()) >= WIDEST.min(SLOPE * apart) {
            f64::from(up >= 0.0)
        } else {
            share(brow, &foot)
        };
        let low = height(foot.z);
        let down = High { stands: low.stands + come * (top.stands - low.stands), plain: low.plain + come * (top.plain - low.plain) };
        if down.stands < stood.stands {
            stood = down;
        }
    }
    stood
}

/// The land at a place among the plateaus `by` it, standing in `treads`:
/// its plateau, standing in low ledges that wander, or as it rolls in
/// sloped country. A face stands in slabs from the ledge at
/// its foot to the ledge at its brow, so it meets both; in sloped country
/// it is as wide as a slope and is left to slope where that is walked.
/// Every slab's edge stands `out` tiles further down its face than it
/// lies.
fn terraced(by: &By, treads: &Treads, out: f64) -> f64 {
    treads.stands(by, out).stands.max(1.0)
}

/// The heights over `land` that the plateaus `by` a place stand at there with
/// their slabs' edges up to `jut` tiles further out, in steps of no more than
/// [`NARROW`], the lowest first: each plateau's own, one lower than another
/// too, or its slabs would be a hole under that one's.
fn slabs(by: &By, treads: &Treads, land: High, jut: f64) -> Vec<High> {
    let last = (jut / NARROW).ceil().max(1.0) as i32;
    let mut heights = Vec::new();
    for brow in by.iter() {
        let stood = |step: i32| {
            let out = jut.min(step as f64 * NARROW);
            land.max(stood(brow, by, land, out, |height| treads.high(height), |brow, foot| treads.share(brow, foot, out)))
        };
        // It stands no lower the further out its edges are, so nothing lies
        // between two steps at one height.
        let mut steps = vec![(0, land, last, stood(last))];
        while let Some((from, low, to, high)) = steps.pop() {
            let higher = high.stands > low.stands;
            if higher && to - from > 1 {
                let mid = (from + to) / 2;
                let stands = stood(mid);
                steps.extend([(from, low, mid, stands), (mid, stands, to, high)]);
            } else if higher {
                heights.push(high);
            }
        }
    }
    heights.sort_by(|a, b| a.stands.total_cmp(&b.stands));
    heights
}

/// How the land stands in ledges at a place: how far the country there
/// has risen from sloped, nought, to stepped, one, how far its ledges'
/// edges wander, how far the ground rolls, and the seed its benches are told by.
struct Treads {
    risen: f64,
    wander: f64,
    roll: f64,
    seed: u64,
}

impl Treads {
    /// The same among the plateaus `by` the place, the ledges melted by the tree, whose
    /// lines are walked and whose points have level ground.
    fn by_line(self, by: &[Stood]) -> Self {
        Treads { risen: self.risen * smoothstep((off_tree(by) - PASS[0]) / SHOULDER), ..self }
    }

    /// The height the land stands at whose plateau is at `height`. The sea's bed, which is
    /// at nought and under, has no ledges.
    fn tread(&self, height: f64) -> f64 {
        if height <= 0.0 {
            return height;
        }
        let stepped = TREAD * ((height + self.roll + self.wander * TREAD.min(SWAY)) / TREAD).round();
        height + self.roll + self.risen * (stepped - height - self.roll)
    }

    fn high(&self, plain: f64) -> High {
        High { stands: self.tread(plain), plain }
    }

    /// The land among the plateaus `by` the place, its slabs' edges `out` tiles
    /// further out.
    fn stands(&self, by: &By, out: f64) -> High {
        stands(by, out, |height| self.high(height), |brow, foot| self.share(brow, foot, out))
    }

    /// How far up the face from `foot` to `brow` the place has come, its slabs'
    /// edges `out` tiles further down it.
    fn share(&self, brow: &Stood, foot: &Stood, out: f64) -> f64 {
        let face = Face::between(brow, foot, self.risen);
        let level = face.come(0.0);
        if face.cut == 0.0 || self.tread(brow.z) - self.tread(foot.z) < JUMP as f64 {
            return level;
        }
        let slabs = face.slabs(brow.z - foot.z);
        level + face.cut * (self.bench((slabs * face.come(face.cut * out)).round(), slabs, brow.z - foot.z, foot) - level)
    }

    /// How far up a face falling `fall` levels to `foot` in so many `slabs` the top of
    /// the `k`th stands. Each bench is as far over an even share of the face or under
    /// it as leaves no slab lower than [`WALL`], and which of the two is told by the
    /// stretch of the wall: cut evenly, a hill on level ground is ringed by its benches.
    fn bench(&self, k: f64, slabs: f64, fall: f64, foot: &Stood) -> f64 {
        if k <= 0.0 || k >= slabs {
            return k / slabs;
        }
        let off = ((1.0 - WALL * slabs / fall) / 2.0).max(0.0);
        let over = simplex_2d(foot.x / STRETCH, foot.y / STRETCH, self.seed ^ noise::BENCHES ^ k as u64) > 0.0;
        (k + if over { off } else { -off }) / slabs
    }
}

/// A bouncer: the tile it stands on, the level of the floor there, the tile over it
/// that it is laid for, and how many levels up it throws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bouncer {
    pub tile: (i32, i32),
    pub level: i32,
    pub onto: (i32, i32),
    pub levels: u8,
}

/// Which ground of an island a place is on: its open ground, or the floor of one of
/// its halls, by its count.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum On {
    Open,
    Hall(usize),
}

/// The places one ground is told by, [`PACE`] apart: the lowest tile of them, how
/// many there are each way, and the first of them among those of every ground. Those
/// of all grounds lie on one lattice, one over another.
struct Lattice {
    on: On,
    low: (i32, i32),
    wide: (i32, i32),
    first: usize,
}

impl Lattice {
    fn count(&self) -> usize {
        (self.wide.0 * self.wide.1) as usize
    }

    fn tile(&self, place: usize) -> (i32, i32) {
        let k = (place - self.first) as i32;
        (self.low.0 + PACE * (k / self.wide.1), self.low.1 + PACE * (k % self.wide.1))
    }

    /// The place on a tile of the lattice, none past where the ground is told.
    fn at(&self, tile: (i32, i32)) -> Option<usize> {
        let (i, j) = ((tile.0 - self.low.0).div_euclid(PACE), (tile.1 - self.low.1).div_euclid(PACE));
        ((0..self.wide.0).contains(&i) && (0..self.wide.1).contains(&j)).then_some(self.first + (i * self.wide.1 + j) as usize)
    }
}

/// An island as one on foot goes over it, told without reading its open tiles,
/// which takes longer than all the rest of it to solve: a lattice of places
/// [`PACE`] apart, each the height of the land there, another to the floor of each
/// hall, and the strides of the ways.
///
/// From one place to the next is climbed where the land between them rises no
/// more than a jump a tile, or by a way; and down is always gone. Whether
/// ground is come to at all, by a way or by a throw, is kept with it.
struct Walks {
    /// The lattice of each ground, that of the open ground first.
    grounds: Vec<Lattice>,
    /// The height of the ground at each place, none at sea or in a hall's walls.
    places: Vec<Option<f64>>,
    /// From which of the six places beside it each is stepped to, a bit each.
    from: Vec<u8>,
    /// Where each stride of a way is, counted on from the places.
    strides: Vec<(i32, i32)>,
    /// What else each is come to from, and how many tiles that is: the strides
    /// beside a stride, a stride and the ground it lies on, the foot of a throw.
    joined: Vec<Vec<(usize, u32)>>,
    /// Whether each is ground a way or a throw comes to.
    common: Vec<bool>,
    /// The last search to settle each, by its number, how many there were, and
    /// what each search has ahead of it, by how far it has gone.
    settled: Vec<u32>,
    searches: u32,
    ahead: Vec<Vec<usize>>,
}

/// The tiles read to lay throws on, each once: that of a ground in a column, none
/// where it has none there or that is under water.
struct Read<'a> {
    island: &'a Island,
    tiles: HashMap<(On, (i32, i32)), Option<Footed>>,
}

/// A dry tile as a throw finds it: its level, the level the rock over it begins at,
/// and whether a way runs over it.
#[derive(Clone, Copy)]
struct Footed {
    level: i32,
    roof: i32,
    road: bool,
}

/// A stretch of ground: the points that stand on it, the plateaus through
/// them and the ways over it, and the legs that come over each point's flat
/// and are a bank across it somewhere ([`banked`]).
struct Stretch {
    points: Vec<Point>,
    ground: Ground,
    banks: Vec<Vec<[Site; 2]>>,
}

impl Stretch {
    /// The stretch of `ground` with `points` on it and the ways of `legs`
    /// over it, none on the open ground, whose ways are its own.
    fn of(points: Vec<Point>, ground: Ground, legs: &[[Site; 2]]) -> Self {
        let banks = points.iter().map(|p| {
            let near = |leg: &&[Site; 2]| off_leg((p.x, p.y), (leg[0].x, leg[0].y), (leg[1].x, leg[1].y)).0 <= p.wide * EDGE[1];
            let high = |leg: &&[Site; 2]| leg.iter().any(|end| end.z - p.z >= JUMP as f64);
            legs.iter().filter(near).filter(high).copied().collect()
        }).collect();
        Stretch { points, ground, banks }
    }
}

/// A hall in the rock: the chambers it is, more than one where they meet, and
/// its floor, a stretch of ground with the rock about it for a shore, on which
/// their landings stand.
pub struct Hall {
    pub chambers: Vec<Chamber>,
    floor: Stretch,
}

impl Hall {
    /// The halls of some `chambers`, with no floor to them yet.
    fn all<'a>(chambers: impl Iterator<Item = &'a Chamber>) -> Vec<Self> {
        let halls = chambers.fold(Vec::new(), |halls: Vec<Vec<Chamber>>, chamber| {
            let (one, mut halls): (Vec<_>, Vec<_>) = halls.into_iter().partition(|chambers| chambers.iter().any(|other| other.meets(chamber)));
            halls.push(one.into_iter().flatten().chain([*chamber]).collect());
            halls
        });
        halls.into_iter().map(|chambers| Hall { floor: Stretch::of(Vec::new(), Ground::of(Vec::new(), &[], 0.0), &[]), chambers }).collect()
    }

    /// The same hall with its floor, ground about its landings and those `ways`
    /// that run in it, as the open ground is about its tree. One well under the
    /// floor its landings make runs beneath it, and one a span's height over that
    /// is a span of rock across the hall. `legs` are all those under ground.
    fn floored(self, ways: &[Vec<At>], legs: &[[Site; 2]], seed: u64) -> Self {
        let points: Vec<Point> = self.chambers.iter().map(|chamber| chamber.landing).collect();
        // Level as far as the chamber goes, and bare in the middle of that.
        let landings = || self.chambers.iter().map(|chamber| Run::about(&placed(&Point { wide: chamber.wide, ..chamber.landing }, seed)));
        let bare = Ground::of(landings().collect(), &[], CHAMBER_WIDE[1] + STRAY);
        let on = |&(x, y, z): &At| self.over((x, y)).is_some_and(|over| z < over) && {
            let (px, py) = strayed((x, y), seed);
            (-APART..SPAN).contains(&(z - bare.at(px, py)))
        };
        let site = |&(x, y, z): &At| {
            let (px, py) = strayed((x, y), seed);
            Site::at((px, py, z))
        };
        let run = ways.iter().flat_map(|way| way.windows(2)).filter(|leg| leg.iter().all(on)).map(|leg| Run { tree: true, ..Run::between(site(&leg[0]), site(&leg[1])) });
        let ground = Ground::of(landings().chain(run).collect(), &[], CHAMBER_WIDE[1] + STRAY);
        Hall { floor: Stretch::of(points, ground, legs), ..self }
    }

    /// The landings in it.
    pub fn landings(&self) -> Vec<Point> {
        self.chambers.iter().map(|chamber| chamber.landing).collect()
    }

    /// The highest the rock over a place of it begins, which is as high as its
    /// chambers there are tall: the land over it, less its rock, may have it lower.
    /// None past its wall, which is one wall round all its chambers and the
    /// mouths of the `ways` into it, by how far off and how high each runs
    /// there: it runs from one into the next where two are near ([`BLENT`]) and
    /// wanders as one, or two walls would cross and leave needles of rock
    /// between.
    fn lid(&self, (x, y): (f64, f64), ways: &[(f64, f64)], seed: u64) -> Option<f64> {
        let near = || self.chambers.iter().filter(|chamber| chamber.holds((x, y)));
        let comes = |way: &&(f64, f64)| near().any(|chamber| (chamber.under()..chamber.over()).contains(&way.1));
        let mouths = ways.iter().filter(comes).map(|way| ROAD - way.0);
        let within = near().map(|chamber| chamber.within((x, y))).chain(mouths).reduce(|a, b| {
            let close = (BLENT - (a - b).abs()).max(0.0);
            a.max(b) + close * close / (4.0 * BLENT)
        })?;
        let frayed = FRAYED * simplex_2d(x / 9.0, y / 9.0, seed ^ noise::HANGS);
        (within + frayed > 0.0).then(|| near().map(|chamber| chamber.landing.z + chamber.tall).fold(f64::NEG_INFINITY, f64::max))
    }

    /// The lowest a way passes over all of it that a place lies in, none where
    /// one lies past its walls.
    fn over(&self, place: (f64, f64)) -> Option<f64> {
        self.chambers.iter().filter(|chamber| chamber.holds(place)).map(Chamber::over).reduce(f64::max)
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
    /// Its open ground, the points on it those of the cloud that have ground of their own.
    open: Stretch,
    /// Its rooms in the rock.
    pub halls: Vec<Hall>,
    /// The ways the solver laid, each a chain of places and heights: the tunnels,
    /// and after them the lines of the tree, the last of them to the shore.
    pub ways: Vec<Vec<(f64, f64, f64)>>,
    /// The points made one with another, whose ground is the wider for them.
    pub left: Vec<Point>,
    /// Those with ground or a room of their own that nothing comes to.
    pub lost: Vec<Point>,
    /// The points only throws come to, by benches, each by its place in [`Island::points`].
    pub risen: Vec<usize>,
    /// The points no way comes to, each by its place in [`Island::points`],
    /// and a place it is flown to from.
    pub flights: Vec<(usize, (f64, f64, f64))>,
    /// All its bouncers, and the tiles nothing grows on for them, each with its level.
    pub bouncers: Vec<Bouncer>,
    bare: HashSet<(i32, i32, i32)>,
    /// Where each bench of a line ends and the next over it begins.
    stairs: Vec<[At; 2]>,
    /// The legs of its tunnels, by the buckets they reach.
    burrows: HashMap<(i32, i32), Vec<[Site; 2]>>,
    /// The columns that grew otherwise than they are drawn ([`Island::grow`]).
    grown: HashMap<(i32, i32), Column>,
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
    pub fn drawn(lattice: &HexLattice, cell: CellId, seed: u64, shaping: &Shaping) -> Option<Self> {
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
        let biome = biome::biome(cell, seed);
        let Composed { mut points, shore, slopes, juts } = compose(&character(cell, seed), &h, &near, &bent, shaping);
        biome::raise(&mut points, biome, f64::from(shaping.height) / 100.0);
        biome::wood(&mut points, biome, &h);
        Some(Cloud { cell, centre, seed: (h(draw::SEED) * u64::MAX as f64) as u64, biome, points, shore, slopes, juts, bounds: throw::Bounds::default(), shaping: *shaping })
    }

    /// The tile a place of the island, from its centre, lies on.
    pub fn tile_at(&self, x: f64, y: f64) -> (i32, i32) {
        let (ox, oy) = hex_to_world(self.centre.0, self.centre.1);
        crate::world_to_hex(ox + x, oy + y)
    }

    /// Its landings, in the order they were drawn: the tile at the middle
    /// of each, and how wide the level ground it asks for is, in tiles.
    pub fn landings(&self) -> impl Iterator<Item = ((i32, i32), f64)> + '_ {
        self.points.iter().filter(|p| p.kind == Kind::Landing).map(|p| (self.tile_at(p.x, p.y), p.wide))
    }
}

impl Island {
    /// The island of `cell` on `lattice` under the world's `seed`, as its
    /// cloud is drawn; none where the cell is open sea.
    pub fn of(lattice: &HexLattice, cell: CellId, seed: u64) -> Option<Self> {
        Cloud::drawn(lattice, cell, seed, &Shaping::default()).map(Self::solve)
    }

    /// The ground and the ways through `cloud`, in one go: nothing of it is tried and taken back.
    /// What nothing comes to stands where it does and is told of ([`Island::lost`]), and is a
    /// fault of the solve.
    pub fn solve(cloud: Cloud) -> Self {
        let mut island = Self::raised(cloud);
        island.grown = island.grow();
        island.water = island.flooded();
        island.fords = island.forded();
        let mut read = Read::new(&island);
        let mut walks = Walks::of(&island, &mut read);
        let open = 0..island.points().len();
        let unwalked: Vec<usize> = open.clone().filter(|&i| !walks.comes(&island, 0, &island.points()[i])).collect();
        let mut bouncers = island.climbed(&mut walks, &mut read);
        bouncers.extend(island.bounced(&mut walks, &mut read));
        let flights = island.glided(&mut walks);
        let lost = open.map(|i| island.points()[i]).filter(|p| !walks.comes(&island, 0, p));
        let rooms = island.halls.iter().enumerate().flat_map(|(k, hall)| hall.landings().into_iter().map(move |p| (k + 1, p)));
        let lost: Vec<Point> = lost.chain(rooms.filter(|(ground, p)| !walks.comes(&island, *ground, p)).map(|(_, p)| p)).collect();
        let over = bouncers.iter().flat_map(|(on, bouncer)| near(bouncer.tile, 1).chain(island.over(bouncer)).map(|tile| (*on, tile))).collect::<Vec<_>>();
        let bare = over.into_iter().filter_map(|(on, tile)| Some((tile.0, tile.1, read.level(on, tile)?))).collect();
        let bouncers = bouncers.into_iter().map(|(_, bouncer)| bouncer).collect();
        (island.bare, island.lost, island.risen, island.flights, island.bouncers) = (bare, lost, unwalked, flights, bouncers);
        island
    }

    /// The points of its open ground: those of its cloud that have ground of their own.
    pub fn points(&self) -> &[Point] {
        &self.open.points
    }

    /// The dry ground and the ways of `cloud`.
    ///
    /// All of it is laid in the plan the ground is read by ([`strayed`]) but the
    /// tunnels, whose tiles are read where they lie.
    fn raised(cloud: Cloud) -> Self {
        let (centre, cell, seed) = (cloud.centre, cloud.cell, cloud.seed);
        let spot = |p: &Point| (p.x, p.y, p.z);
        let shore: Vec<(f64, f64)> = cloud.shore.iter().map(|&at| strayed(at, seed)).collect();
        let claims = Claims::of(&cloud);
        let (given, points, keeps) = (&claims.given, &claims.points, &claims.keeps);
        let owns: Vec<usize> = keeps.iter().copied().filter(|&i| !claims.covered(i)).collect();
        let owned: Vec<Point> = owns.iter().map(|&i| points[i]).collect();
        // All the ground of each, by whose it is, their own before what they have over the rest.
        let has = |i: usize| claims.circles(i).map(move |circle| (i, circle));
        let grounds: Vec<(usize, Point)> = owns.iter().flat_map(|&i| has(i).take(1)).chain(owns.iter().flat_map(|&i| has(i).skip(1))).collect();
        let bare = Ground::of(grounds.iter().map(|(_, circle)| Run::about(circle)).collect(), &shore, WIDEST);
        // The points that may be flown to, and from which others and how far: from any that stands
        // high enough over it where its own ground ends, which is there whatever is laid.
        let stands: Vec<(Stand, Vec<(usize, f64)>)> = (0..owns.len())
            .filter_map(|k| Stand::of(&grounds, k, &Point { wide: claims.reach(owns[k]), ..owned[k] }, &bare))
            .map(|stand| {
                let p = &owned[stand.point];
                let overlooks = |other: &Point| {
                    let far = (other.x - p.x).span(other.y - p.y);
                    (other.z > p.z + OVER + FLIGHT * (far - other.wide).max(GAP)).then_some(far)
                };
                let mut from: Vec<(usize, f64)> = owns.iter().zip(&owned).filter_map(|(&i, other)| Some((i, overlooks(other)?))).collect();
                from.sort_by(|a, b| a.1.total_cmp(&b.1));
                (Stand { point: owns[stand.point], ..stand }, from)
            })
            .filter(|(_, from)| !from.is_empty())
            .collect();

        // The tree through the points and down to the shore that asks the least.
        // A line turns well inside the shore.
        let kept = |(x, y): (f64, f64)| {
            let (inside, (ux, uy)) = shored(&shore, (x, y));
            let short = (INSHORE - inside).max(0.0);
            (x + ux * short, y + uy * short)
        };
        // A line is level over the ground of a point at either end, and climbs between.
        let wide = |place: At| owns.iter().find(|&&i| (points[i].x, points[i].y) == flat(place)).map_or(if place.2 == STRAND { LANDS } else { 0.0 }, |&i| claims.reach(i));
        let need = |a: At, b: At, climb: f64| wide(a) + wide(b) + climb;
        let asks = |a: At, b: At| (a.0 - b.0).span(a.1 - b.1).max(need(a, b, (a.2 - b.2).abs() / CLIMBS));
        // How many throws a climb takes, each a little under the most one goes up.
        let most = (cloud.bounds.high as f64 - OVERSHOT as f64 - 2.0 * ITS).max(HIGH_WALL);
        let throws = |climb: f64| (climb / most).ceil().max(1.0);
        // One long enough for its climb is walked, and a shorter one goes up by benches.
        let walks = |line: &[At]| {
            let (a, b) = (line[0], line[line.len() - 1]);
            SLACK * line.windows(2).map(|leg| (leg[1].0 - leg[0].0).span(leg[1].1 - leg[0].1)).sum::<f64>() >= need(a, b, (b.2 - a.2).abs() / CLIMBS)
        };
        let stepped = |line: &[At]| {
            let (a, b) = (line[0], line[line.len() - 1]);
            if walks(line) { terraces(line, [a, b].map(wide), seed) } else { stair(line, throws((b.2 - a.2).abs()) as usize, [a, b].map(wide)) }
        };
        // A line stays inside the shore, across a bay too, and comes as far in from an end that
        // lies nearer it as soon as it goes on from there.
        let ashore = |line: &[At]| {
            let inside = |place: At| shored(&shore, flat(place)).0;
            let ends = [line[0], line[line.len() - 1]].map(|end| (end, inside(end)));
            let least = |at: At| ends.iter().map(|&(end, inside)| inside + COMES_IN * (at.0 - end.0).span(at.1 - end.1)).fold(INLAND, f64::min);
            paces(line).into_iter().all(|at| inside(at) >= least(at) - 0.01)
        };
        // Each line is the first of `joins`, those that are walked before benches, those to
        // the highest before the rest and of those the ones asking the least,
        // that is as long as it needs and runs clear of every line laid before
        // it and of the ground of every point but its own
        // ends: none where no line does. The highest need the longest, and there is room for
        // that only while few are laid.
        //
        // A point is joined by a flight as well, which asks as much as it is
        // long: so one that stands high over all beside it, a long climb up,
        // is flown to where high ground lies nearer than that. It is a join
        // from a point to the one that `stands`.
        //
        // A join no line runs clear for is `shut` for good, since what is laid
        // before it only grows.
        let lay = |lines: &[Vec<At>], flown: &[&Stand], shut: &mut HashSet<[u64; 6]>, mut joins: Vec<(f64, At, Join)>| {
            let high = |join: &Join| match join {
                Join::Way(to) | Join::Throws(to, _) => to.2,
                Join::Flight(k) => points[stands[*k].0.point].z,
            };
            let thrown = |join: &Join| matches!(join, Join::Throws(..));
            joins.sort_by(|a, b| thrown(&a.2).cmp(&thrown(&b.2)).then(high(&b.2).total_cmp(&high(&a.2))).then(a.0.total_cmp(&b.0)));
            for (_, a, join) in joins {
                let (b, climbs) = match join {
                    Join::Way(b) => (b, SLACK * (b.2 - a.2).abs() / CLIMBS),
                    Join::Throws(b, long) => (b, long),
                    Join::Flight(k) => {
                        let stand = &stands[k].0;
                        let apart = |other: &&Stand| {
                            let (p, q) = (&points[stand.point], &points[other.point]);
                            (p.x - q.x).span(p.y - q.y) >= stand.out + other.out
                        };
                        if lines.iter().all(|line| stand.clear(&points[stand.point], line)) && flown.iter().all(apart) {
                            return Some(Laid::Flight(k));
                        }
                        continue;
                    }
                };
                let ends = [a.0, a.1, a.2, b.0, b.1, climbs].map(f64::to_bits);
                if shut.contains(&ends) {
                    continue;
                }
                let top = if a.2 > b.2 { a } else { b };
                let (about, need) = (wide(top), need(a, b, climbs));
                // Straight out over the ground of either end, and turning only past that.
                let past = |shape: usize| {
                    let (far, [wa, wb]) = ((b.0 - a.0).span(b.1 - a.1), [a, b].map(wide).map(|wide| if wide > 0.0 { wide + ROAD } else { 0.0 }));
                    let edge = |on: f64, z: f64| (a.0 + (b.0 - a.0) * on / far, a.1 + (b.1 - a.1) * on / far, z);
                    let mut line = (wa + wb < far).then(|| climb(edge(wa, a.2), edge(far - wb, b.2), shape, climbs, kept)).flatten()?;
                    if wa > 0.0 { line.insert(0, a) } else { line[0] = a }
                    if wb > 0.0 { line.push(b) } else { *line.last_mut()? = b }
                    Some(line)
                };
                let shapes = climb(a, b, 0, need, kept).filter(|line| line.len() == 2).into_iter()
                    .chain(ROUND.into_iter().flat_map(|out| [true, false].map(|left| rounded(a, b, left, about + out, need, kept))).flatten())
                    .chain((0..SHAPES).filter_map(past));
                let clear = |line: &Vec<At>| aside(line, lines) && ashore(line) && stands_clear(&stepped(line), seed, lines, grounds.iter().map(|(_, p)| p)) && flown.iter().all(|stand| stand.clear(&points[stand.point], line));
                if let Some(line) = shapes.into_iter().find(clear) {
                    return Some(Laid::Way(line));
                }
                shut.insert(ends);
            }
            None
        };
        // The tree grown from one point: its lines, the points on it, those of them
        // flown to and the places along its lines another may leave from, the middles
        // of the terraces as long as a way is wide, off the ground of any point. To each point not yet on it, by
        // a line from a point that is or from anywhere along a line, never from one flown to,
        // or by a flight from any of them.
        let middles = |line: &[At]| {
            let own = [line[0], line[line.len() - 1]].map(|end| (flat(end), wide(end)));
            let off = |place: &At| own.iter().all(|&(end, wide)| (place.0 - end.0).span(place.1 - end.1) > wide);
            stepped(line).iter().filter(|step| long(&step.path) >= ASIDE).map(Terrace::middle).filter(off).collect::<Vec<At>>()
        };
        let end = |line: &[At]| points.iter().position(|p| line.last() == Some(&spot(p)));
        let along = |lines: &[Vec<At>]| lines.iter().flat_map(|line| middles(line)).collect::<Vec<At>>();
        // From the sea: the line up from the shore that asks the least is its first, and all
        // that is joined is come to from there.
        let dry = || owns.iter().copied();
        let strand = || shore.iter().map(|&(x, y)| (x, y, STRAND));
        let down: Vec<(f64, At, Join)> = dry().map(|i| spot(&points[i])).flat_map(|at| strand().flat_map(move |shore| [(at, shore, None), (shore, at, Some(at.2 - shore.2))])).filter_map(|(from, to, climb)| match climb {
            None => Some((asks(from, to), from, Join::Way(to))),
            Some(climb) => (climb > HIGH_WALL).then(|| {
                let long = throws(climb) * BENCH;
                ((from.0 - to.0).span(from.1 - to.1).max(need(from, to, long)), from, Join::Throws(to, long))
            }),
        }).collect();
        let down = match lay(&[], &[], &mut HashSet::new(), down) {
            Some(Laid::Way(line)) => Some(line),
            _ => None,
        };
        let root = dry().find(|&i| down.as_ref().is_some_and(|line| [line[0], line[line.len() - 1]].contains(&spot(&points[i])))).or(dry().next_back()).unwrap_or(0);
        let mut lines: Vec<Vec<At>> = Vec::from_iter(down);
        // Where that can grow no further another tree is begun, from the highest it does not come
        // to. Which tree each point and each joint is of, that from the sea the first:
        let (mut on, mut flown, mut joints) = (vec![root], Vec::<usize>::new(), along(&lines));
        let mut trees: Vec<(Vec<usize>, Vec<At>)> = vec![(vec![root], joints.clone())];
        let tree_of = |trees: &[(Vec<usize>, Vec<At>)], from: At| trees.iter().position(|(on, joints)| joints.contains(&from) || on.iter().any(|&i| spot(&points[i]) == from)).unwrap_or(0);
        let mut shut = HashSet::new();
        loop {
            let held: Vec<&Stand> = flown.iter().map(|&k| &stands[k].0).collect();
            let foot: Vec<usize> = on.iter().copied().filter(|i| held.iter().all(|stand| stand.point != *i)).collect();
            let mut joins: Vec<(f64, At, Join)> = Vec::new();
            let free: Vec<usize> = owns.iter().copied().filter(|i| !on.contains(i)).collect();
            for to in free.iter().map(|&i| spot(&points[i])) {
                joins.extend(foot.iter().map(|&j| spot(&points[j])).chain(joints.iter().copied()).map(|from| (asks(from, to), from, Join::Way(to))));
            }
            for (k, (_, from)) in stands.iter().enumerate().filter(|(_, (stand, _))| free.contains(&stand.point)) {
                joins.extend(from.iter().find(|(j, _)| on.contains(j)).map(|&(j, far)| (far, spot(&points[j]), Join::Flight(k))));
            }
            for to in free.iter().map(|&i| spot(&points[i])) {
                let under = foot.iter().map(|&j| spot(&points[j])).chain(joints.iter().copied()).filter(|from| to.2 - from.2 > HIGH_WALL);
                joins.extend(under.map(|from| (from, throws(to.2 - from.2) * BENCH)).map(|(from, long)| ((from.0 - to.0).span(from.1 - to.1).max(need(from, to, long)), from, Join::Throws(to, long))));
            }
            match lay(&lines, &held, &mut shut, joins) {
                Some(Laid::Flight(k)) => {
                    on.push(stands[k].0.point);
                    // Of the tree it is flown to from.
                    let from = stands[k].1.iter().map(|(j, _)| *j).find(|j| trees.iter().any(|(on, _)| on.contains(j)));
                    let tree = trees.iter().position(|(on, _)| from.is_some_and(|j| on.contains(&j))).unwrap_or(0);
                    trees[tree].0.push(stands[k].0.point);
                    flown.push(k);
                }
                Some(Laid::Way(line)) => {
                    let tree = tree_of(&trees, line[0]);
                    on.extend(end(&line));
                    trees[tree].0.extend(end(&line));
                    let new = along(std::slice::from_ref(&line));
                    joints.extend(&new);
                    trees[tree].1.extend(new);
                    lines.push(line);
                }
                None => {
                    let Some(next) = free.first().copied() else { break };
                    on.push(next);
                    trees.push((vec![next], Vec::new()));
                }
            }
        }
        // The line to the shore is told of last.
        let first = lines.len().min(1);
        lines.rotate_left(first);
        let flown: Vec<&Stand> = flown.into_iter().map(|k| &stands[k].0).collect();

        // The ground: the terraces of the lines and the slopes between them, the
        // points on them, and the gaps round what is flown to.
        let flies = |i: usize| flown.iter().any(|stand| stand.point == i);
        let steps: Vec<Vec<Terrace>> = lines.iter().map(|line| stepped(line)).collect();
        let joined = || {
            let stand = owns.iter().map(|&i| {
                let site = Site { walled: flies(i), ..Site::at(spot(&points[i])) };
                Run { from: site, to: site, tree: !flies(i), ..Run::about(&points[i]) }
            });
            let more = grounds[owns.len()..].iter().map(|(i, circle)| Run { tree: !flies(*i), ..Run::about(circle) });
            stand.chain(more).chain(steps.iter().flat_map(|steps| runs(steps, seed))).collect::<Vec<Run>>()
        };
        let mut ground = Ground::of(joined(), &shore, WIDEST);
        if !flown.is_empty() {
            let gaps: Vec<Run> = flown.iter().flat_map(|stand| stand.gap(&points[stand.point], &ground)).collect();
            ground = Ground::of(joined().into_iter().chain(gaps).collect(), &shore, WIDEST);
        }
        // The rock is hollow where a point's middle is in it, and nowhere else: under any other's
        // ground it goes all the way down.
        let chambers: Vec<Chamber> = keeps.iter().filter(|&&i| claims.covered(i)).map(|&i| Chamber::of(&given[i])).collect();
        // The tunnels: from the points of the tree and its lines, where they are level, under the finished
        // land to each hall, and on from there to the landings of its rooms; and to each point
        // with ground that no line comes to, up or down through its own rock.
        let lie = |&(x, y, z): &At| {
            let (x, y) = unstrayed((x, y), seed);
            (x, y, z)
        };
        // Whose the ground about each run is: a landing's, and that along the terraces of a line
        // that is walked. A tunnel to any of it is a way to all.
        let of = |i: usize| trees.iter().position(|(on, _)| on.contains(&i)).map(|tree| Whose { tree, flown: flies(i), middle: Some((points[i].x, points[i].y)) });
        let whose: Vec<Option<Whose>> = grounds.iter().map(|&(i, _)| of(i)).chain(lines.iter().zip(&steps).flat_map(|(line, steps)| {
            let of = walks(line).then(|| Whose { tree: tree_of(&trees, line[0]), flown: false, middle: None });
            runs(steps, seed).into_iter().map(move |run| of.filter(|_| run.slope.is_none()))
        })).collect();
        let halls = Hall::all(chambers.iter());
        // What is flown to leads back up to none of its tree, so it is come to by that or not at all.
        let alone = trees.iter().enumerate().skip(1).flat_map(|(tree, (on, _))| on.iter().filter(|&&i| !flies(i)).map(move |&i| (tree, given[i])));
        let alone = alone.map(|(by, landing)| Room { hall: None, chamber: Chamber { landing, wide: landing.wide, tall: 0.0 }, by });
        let caverns = halls.iter().enumerate().flat_map(|(h, hall)| hall.chambers.iter().map(move |&chamber| (h, chamber)));
        let rooms: Vec<Room> = caverns.enumerate().map(|(k, (h, chamber))| Room { hall: Some(h), chamber, by: trees.len() + k }).chain(alone).collect();
        let tunnels = Bores::new(&ground, &whose, seed, &rooms, &halls).through(trees.len());

        let tunnels: Vec<Vec<At>> = tunnels.iter().map(|tunnel| strides(tunnel)).collect();
        let legs: Vec<[Site; 2]> = tunnels.iter().flat_map(|way| way.windows(2)).map(|leg| [leg[0], leg[1]].map(Site::at)).collect();
        let halls = halls.into_iter().map(|hall| hall.floored(&tunnels, &legs, seed)).collect();
        let mut ways: Vec<Vec<At>> = tunnels.into_iter().chain(lines.iter().zip(&steps).filter(|(line, _)| walks(line)).map(|(_, steps)| strides(&told(steps)).iter().map(lie).collect())).collect();
        // Where the line from the shore goes up by benches, as far as it is walked.
        if let Some(steps) = lines.iter().zip(&steps).next_back().filter(|(line, _)| !walks(line)).map(|(_, steps)| steps) {
            ways.push(strides(&steps[0].path.iter().rev().map(|&(x, y)| (x, y, steps[0].z)).collect::<Vec<At>>()).iter().map(lie).collect());
        }
        let stairs = lines.iter().zip(&steps).filter(|(line, _)| !walks(line)).flat_map(|(_, steps)| steps.windows(2)).map(|pair| {
            let (end, start) = (pair[0].path[pair[0].path.len() - 1], pair[1].path[0]);
            [lie(&(end.0, end.1, pair[0].z)), lie(&(start.0, start.1, pair[1].z))]
        }).collect();
        // Those with ground of their own, each by its place among them from here on.
        let own: Vec<usize> = (0..points.len()).filter(|i| owns.contains(i)).collect();
        let open = Stretch::of(own.iter().map(|&i| given[i]).collect(), ground, &[]);
        Island { centre, cell, seed, cloud, open, halls, ways, left: claims.left.clone(), lost: Vec::new(), risen: Vec::new(), flights: Vec::new(), stairs, bouncers: Vec::new(), bare: HashSet::new(), burrows: bucketed(legs), grown: HashMap::new(), water: HashMap::new(), fords: HashMap::new(), woods: OnceLock::new() }
    }

    /// Whether a way is walked from one place of it to the next and back, by the tiles as they
    /// came to be: along its middle or to a side of that, from floor to floor at its height,
    /// none more than a jump over the last.
    fn trodden(&self, a: At, b: At) -> bool {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let far = dx.span(dy).max(1e-9);
        let count = (2.0 * far).ceil() as usize;
        [0.0, 1.5, -1.5].into_iter().any(|aside: f64| {
            let mut last = None;
            (0..=count).map(|k| k as f64 / count as f64).all(|on| {
                let (q, r) = self.cloud.tile_at(a.0 + dx * on - dy / far * aside, a.1 + dy * on + dx / far * aside);
                let height = a.2 + (b.2 - a.2) * on;
                let off = |level: i32| (f64::from(level) - height).abs();
                let floor = self.at(q, r).tiles().map(|floor| floor.spot.level).min_by(|&a, &b| off(a).total_cmp(&off(b))).filter(|&level| off(level) <= ITS);
                let steps = floor.is_some_and(|level| last.is_none_or(|last: i32| (last - level).abs() <= JUMP as i32));
                last = floor;
                steps
            })
        })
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

    /// The height the flat of a point of `on` holds a place at, where one
    /// does: the nearest point's, as far as it is wide. The flat lies on the
    /// point's own plateau alone, and on none of the slopes that leave it, and in a
    /// hall stops at a way over it no
    /// one there could step up to: past any of them it would be a hole in the
    /// ground about it.
    fn flat(&self, on: &Stretch, place: (f64, f64)) -> Option<f64> {
        self.flat_by(on, place, || lain(&self.by(on, place)))
    }

    /// The same, where the ground through the cloud `lies` at a height there.
    fn flat_by(&self, on: &Stretch, (x, y): (f64, f64), lies: impl FnOnce() -> f64) -> Option<f64> {
        let (far, k, p) = on.points.iter().enumerate().map(|(k, p)| ((p.x - x).span(p.y - y), k, p)).min_by(|a, b| a.0.total_cmp(&b.0))?;
        // Its edge wanders in and out of its width by which way from the
        // point it lies, and never by how far: a piece of a flat apart
        // from it is a hole in the ground it lies in.
        let out = p.wide / far.max(1e-9);
        let wander = simplex_2d((p.x + (x - p.x) * out) / 9.0, (p.y + (y - p.y) * out) / 9.0, self.seed ^ noise::EDGE);
        let edge = (EDGE[0] + EDGE[1]) / 2.0 + (EDGE[1] - EDGE[0]) / 2.0 * wander;
        let cut = || on.banks[k].iter().any(|&[a, b]| crossing((p.x, p.y), (x, y), (a.x, a.y), (b.x, b.y)).is_some_and(|(_, t)| banked(p, a.z + (b.z - a.z) * t)));
        (far <= p.wide * edge && !cut() && (lies() - p.z).abs() < 0.05).then_some(p.z)
    }

    /// How far the ground rolls off its resolved height at a place.
    fn roll(&self, (x, y): (f64, f64)) -> f64 {
        ROLL * simplex_2d(x / 24.0, y / 24.0, self.seed ^ noise::ROLL)
    }

    /// The land at a place, whether a line of the tree runs over it, and the slabs
    /// that stand open over it, lowest first,
    /// each by the height of its edge and of its top. Where the sea lies
    /// there, the height of its floor.
    ///
    /// Slabs stand in stretches of brows and off every point's flat and every
    /// line:
    /// the land the place would lie on were every face's edge a few
    /// tiles further out. So the slabs are the land itself, moved: whole
    /// along every edge, each level with the land behind it, one under a
    /// higher one too, or its edge would hang in the air past that one's.
    /// One too low over what is under it for that to lie open is rock down
    /// to it, which stands as high.
    fn land(&self, place: (f64, f64)) -> Result<Land, f64> {
        let roll = self.roll(place);
        let by = self.by(&self.open, place);
        let walked = off_line(&by) <= ROAD;
        if let Some(height) = self.flat_by(&self.open, place, || lain(&by)) {
            return Ok(Land { height, walked, slabs: Vec::new() });
        }
        let (treads, jut) = (self.treads(place, roll).by_line(&by), self.jut(place, &by));
        let land = treads.stands(&by, 0.0);
        if by.off() && land.stands < 0.5 {
            return Err(land.stands);
        }
        let mut land = land.max(High { stands: 1.0, plain: 1.0 });
        let mut open: Vec<(High, High)> = Vec::new();
        // Which slabs lie open is told by their heights before the ledges are cut
        // in them, with room for a ledge and what rounds to it: told by those,
        // one would be open at a tile here and there where its ledges leave it
        // the room.
        // None does where the highest stands too low over the land for one, and the
        // land is as high as that.
        let highest = if jut > 0.0 { treads.stands(&by, jut) } else { land };
        let slabs = if highest.stands - land.stands > SPAN { slabs(&by, &treads, land, jut) } else { vec![highest] };
        for high in slabs {
            let top = open.last_mut().map_or(&mut land, |(_, top)| top);
            if high.plain - top.plain > SPAN + TREAD {
                open.push((high, high));
            } else {
                *top = top.max(high);
            }
        }
        Ok(Land { height: land.stands, walked, slabs: open.into_iter().map(|(edge, top)| (edge.stands, top.stands)).collect() })
    }

    /// The height of the top of the land at a place, a brow's where one stands
    /// over it: what [`Island::land`] says of it, sooner, since what lies under
    /// a brow is not asked. None where the sea lies.
    fn brow(&self, place: (f64, f64)) -> Option<f64> {
        let by = self.by(&self.open, place);
        let treads = self.treads(place, self.roll(place)).by_line(&by);
        if by.off() && treads.stands(&by, 0.0).stands < 0.5 {
            return None;
        }
        Some(self.flat_by(&self.open, place, || lain(&by)).unwrap_or_else(|| terraced(&by, &treads, self.jut(place, &by).max(0.0))))
    }

    /// The height of the floor of a hall at a place: the
    /// land by the open ground's own rule, with no brow under the rock.
    fn floor(&self, on: &Stretch, place: (f64, f64)) -> f64 {
        let by = self.by(on, place);
        self.flat_by(on, place, || lain(&by)).unwrap_or_else(|| terraced(&by, &self.treads(place, self.roll(place)).by_line(&by), 0.0))
    }

    /// The plateaus of a stretch by a place, as the plan has it ([`strayed`]).
    fn by(&self, on: &Stretch, place: (f64, f64)) -> By {
        let (x, y) = strayed(place, self.seed);
        on.ground.by(x, y)
    }

    /// How far a brow juts at a place, none where it is no more than nought. A
    /// slab juts no further than half as far as the place lies off a flat, so
    /// its reach changes by less than a tile from one tile to the next and
    /// every tile of it joins the slab behind it, nor as it lies off the slope
    /// along a line, by the plateaus `by` it.
    fn jut(&self, (x, y): (f64, f64), by: &[Stood]) -> f64 {
        let jut = JUT * (simplex_2d(x / BROWS, y / BROWS, self.seed ^ noise::BROWS) + self.cloud.juts).min(1.0);
        if jut <= 0.0 {
            return jut;
        }
        let off = self.points().iter().map(|p| (p.x - x).span(p.y - y) - p.wide * EDGE[1]).fold(f64::INFINITY, f64::min);
        jut.min(off / 2.0).min(juts(by))
    }

    /// How the land at a place, the ground there rolling by `roll`,
    /// stands in ledges.
    fn treads(&self, (x, y): (f64, f64), roll: f64) -> Treads {
        // Sloped country comes on over a margin, its ledges' risers
        // shrinking into it and its faces widening.
        let wander = WANDER * (simplex_2d(x / 45.0, y / 45.0, self.seed ^ noise::WANDER[0]) + 0.2 * simplex_2d(x / 12.0, y / 12.0, self.seed ^ noise::WANDER[1]));
        Treads { risen: self.risen((x, y)), wander, roll, seed: self.seed }
    }

    /// How far the country at a place has risen from sloped, nought, to
    /// stepped, one.
    fn risen(&self, (x, y): (f64, f64)) -> f64 {
        let country = simplex_2d(x / COUNTRY, y / COUNTRY, self.seed ^ noise::COUNTRY);
        ((country - SLOPED - self.cloud.slopes) / MELT).clamp(0.0, 1.0)
    }

    /// The water of the island, risen at each spring of its cloud and
    /// poured over its dry tiles, under a roof as in the open: lowest
    /// ground first, and over level ground by the shortest way, winding,
    /// until it comes to the sea, to the mouth of a way under ground or to
    /// the course of a spring before. It crosses a way, and goes down one,
    /// or the slope by it, only once it has found no other ground so low: a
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
                let dry = self.dry(q, r);
                let line = off_line(&self.by(&self.open, self.local(q, r))) <= ROAD + SHOULDER;
                dry.tiles().enumerate().map(|(k, Floor { spot, roof, bored, .. })| Lies { level: dry.runs_at(k), roof, way: spot.road || k == 0 && line, bored }).collect()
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
            // How high the water stood over each tile as it went on: as high as
            // the floor of a mouth to go in there.
            let mouth = if ground(end).bored { ground(end).level } else { 0 };
            let mut high = water.get(&end).map_or(mouth, |over| over.level);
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

    /// The columns of the island that grow otherwise than they are drawn.
    ///
    /// The plan is drawn with lines and a tile is one height, so what is drawn
    /// thinner than a tile comes to a tile here and none beside it. So no tile stands
    /// by its own place in the plan alone: each grows from the one beside it. Rock is
    /// rock where it grows on from rock that stands, and ground is the plateau's it
    /// is drawn on where it grows on from a tile of the island that is walked out of,
    /// one it is no more than a jump up to. Ground that comes to a tile from no side
    /// so is not there: the tile grows with the lowest ground beside it, as a tile of
    /// that. And air in the rock that nothing opens to is rock.
    fn grow(&self) -> HashMap<(i32, i32), Column> {
        let tile = |&(x, y): &(f64, f64)| self.cloud.tile_at(x, y);
        let span = |of: fn((i32, i32)) -> i32| {
            let ends = || self.cloud.shore.iter().map(tile).map(of);
            (ends().min().unwrap_or(0) - EDGED, ends().max().unwrap_or(0) + EDGED)
        };
        let ((lq, hq), (lr, hr)) = (span(|tile| tile.0), span(|tile| tile.1));
        let (wide, deep) = ((hq - lq + 1) as usize, (hr - lr + 1) as usize);
        let place = |at: usize| (lq + (at / deep) as i32, lr + (at % deep) as i32);
        let beside = |at: usize| {
            let (q, r) = ((at / deep) as i32, (at % deep) as i32);
            DIRECTIONS.into_iter().map(move |(dq, dr)| (q + dq, r + dr)).filter(move |&(q, r)| (0..wide as i32).contains(&q) && (0..deep as i32).contains(&r)).map(move |(q, r)| q as usize * deep + r as usize)
        };
        // Much of an island is ground no wall stands near, where all is as it is drawn
        // and joined, and so is whatever tile lies beside it: it is told a few tiles
        // apart, and none of it is read.
        let told = (wide / TOLD as usize + 1, deep / TOLD as usize + 1);
        let level: Vec<bool> = (0..told.0 * told.1).map(|k| self.level_about(self.local(lq + TOLD * (k / told.1) as i32, lr + TOLD * (k % told.1) as i32))).collect();
        let plain = |at: usize| {
            let [q, r] = [at / deep, at % deep].map(|at| (at + TOLD as usize / 2) / TOLD as usize);
            q < told.0 && r < told.1 && level[q * told.1 + r]
        };
        let plain: Vec<bool> = (0..wide * deep).map(plain).collect();
        let mut columns: Vec<Column> = (0..wide * deep).map(|at| match plain[at] {
            true => Column { top: Spot::land(0.0), under: Vec::new() },
            false => self.drawn(place(at).0, place(at).1),
        }).collect();
        let mut grown = HashSet::new();

        // The rock, out from what every column stands on.
        let runs = |column: &Column| column.under.len() + 1;
        let run = |column: &Column, k: usize| (column.under.get(k).map_or(i32::MIN, |next| next.roof + 1), if k == 0 { column.top.level } else { column.under[k - 1].spot.level });
        let mut stands: Vec<u32> = columns.iter().map(|column| 1 << (runs(column) - 1)).collect();
        let mut on: Vec<(usize, usize)> = (0..columns.len()).filter(|&at| runs(&columns[at]) > 1).flat_map(|at| beside(at).map(|side| (side, runs(&columns[side]) - 1)).chain([(at, runs(&columns[at]) - 1)]).collect::<Vec<_>>()).collect();
        while let Some((at, k)) = on.pop() {
            let (low, high) = run(&columns[at], k);
            for side in beside(at).filter(|&side| runs(&columns[side]) > 1) {
                for j in 0..runs(&columns[side]) {
                    let (from, to) = run(&columns[side], j);
                    if stands[side] >> j & 1 == 0 && from <= high && to >= low {
                        stands[side] |= 1 << j;
                        on.push((side, j));
                    }
                }
            }
        }
        for (at, column) in columns.iter_mut().enumerate().filter(|(at, column)| stands[*at] + 1 != 1 << runs(column)) {
            for k in (0..runs(column) - 1).rev().filter(|k| stands[at] >> k & 1 == 0) {
                if k == 0 {
                    column.top = column.under.remove(0).spot;
                } else {
                    let over = column.under.remove(k - 1);
                    (column.under[k - 1].roof, column.under[k - 1].lid) = (over.roof, over.lid);
                }
            }
            grown.insert(at);
        }

        // The ground, back from the sea.
        let floors = |column: &Column| column.under.len() + 1;
        let floor = |column: &Column, k: usize| if k == 0 { (column.top, i32::MAX) } else { (column.under[k - 1].spot, column.under[k - 1].roof) };
        let foot = |spot: &Spot| if spot.sea() { 0 } else { spot.level };
        let mut joined: Vec<u32> = columns.iter().zip(&plain).enumerate().map(|(at, (column, &open))| if open { u32::MAX } else { u32::from(column.top.sea() || beside(at).any(|side| plain[side])) }).collect();
        let mut out: Vec<(usize, usize)> = (0..columns.len()).filter(|&at| joined[at] == 1).map(|at| (at, 0)).collect();
        let mut shut: BinaryHeap<Reverse<(i32, usize, usize, usize, usize)>> = BinaryHeap::new();
        loop {
            while let Some((at, k)) = out.pop() {
                let (here, over) = floor(&columns[at], k);
                for side in beside(at) {
                    for j in 0..floors(&columns[side]) {
                        let (there, roof) = floor(&columns[side], j);
                        if joined[side] >> j & 1 == 1 || foot(&here).max(foot(&there)) >= over.min(roof) {
                            continue;
                        }
                        if foot(&here) - foot(&there) <= JUMP as i32 {
                            joined[side] |= 1 << j;
                            out.push((side, j));
                        } else {
                            shut.push(Reverse((foot(&here), side, j, at, k)));
                        }
                    }
                }
            }
            // What is come to from nowhere grows with the lowest beside it.
            let Some(Reverse((_, side, j, at, k))) = shut.pop() else { break };
            if joined[side] >> j & 1 == 1 {
                continue;
            }
            let spot = Spot { road: false, ..floor(&columns[at], k).0 };
            grown.insert(side);
            match j.checked_sub(1).map(|j| &mut columns[side].under[j]) {
                None => columns[side].top = spot,
                Some(under) if under.roof - spot.level >= HEADROOM => under.spot = spot,
                // No one has the room to stand there: it is rock.
                Some(_) => continue,
            }
            joined[side] |= 1 << j;
            out.push((side, j));
        }
        for (at, column) in columns.iter_mut().enumerate() {
            for k in (1..floors(column)).rev().filter(|k| joined[at] >> k & 1 == 0) {
                column.under.remove(k - 1);
                grown.insert(at);
            }
        }
        grown.into_iter().map(|at| (place(at), columns[at].clone())).collect()
    }

    /// Whether the ground is open for [`OPENED`] tiles about a place, or all sea: no
    /// wall of its plateaus comes so near, up or down, nor the edge of a flat, a hall
    /// or a tunnel.
    fn level_about(&self, (x, y): (f64, f64)) -> bool {
        let by = self.by(&self.open, (x, y));
        if by.off() && by.coast.as_ref().is_none_or(|coast| coast.inside < -(WIDEST / 2.0 + JUT + STRAY + OPENED)) {
            return true;
        }
        let flats = || self.points().iter().map(|p| ((p.x - x).span(p.y - y), p.wide)).all(|(far, wide)| far + OPENED < wide * EDGE[0] || far - OPENED > wide * EDGE[1]);
        let halls = || self.halls.iter().flat_map(|hall| &hall.chambers).all(|chamber| chamber.within((x, y)) < -FRAYED - BLENT - OPENED);
        let tunnels = || self.burrows.values().flatten().all(|[a, b]| off_leg((x, y), (a.x, a.y), (b.x, b.y)).0 > ROAD + OPENED);
        if !flats() || !halls() || !tunnels() {
            return false;
        }
        let treads = self.treads((x, y), self.roll((x, y))).by_line(&by);
        let [low, here, high] = [-OPENED, 0.0, OPENED + self.jut((x, y), &by).max(0.0)].map(|out| treads.stands(&by, out));
        let walled = |low: f64, high: f64| high - here.stands > JUMP as f64 || here.stands - low > JUMP as f64;
        let sloped = |stood: &Stood| {
            let run = &self.open.ground.runs[stood.run as usize];
            run.slope.is_some() && stood.far < by[0].far + 2.0 * OPENED && {
                let [low, high] = run.between_about(strayed((x, y), self.seed), OPENED);
                high - here.plain > JUMP as f64 || here.plain - low > JUMP as f64
            }
        };
        !walled(low.stands, high.stands) && !by.iter().any(sloped)
    }

    /// The column at (q, r) with no water over it, as it grew ([`Island::grow`]).
    fn dry(&self, q: i32, r: i32) -> Column {
        self.grown.get(&(q, r)).cloned().unwrap_or_else(|| self.drawn(q, r))
    }

    /// The column at (q, r) as the plan has it: its ground, a way's
    /// where one runs over it, and under it the land beneath a brow, the floors of
    /// the tunnels that pass there and of the halls
    /// ([`Island::hollows`]), each with its
    /// headroom and more beneath what stands over it, the rock over it
    /// arched from the tunnel's sides to its middle and never thinner than a
    /// level. Where the land stands less than a headroom over the highest
    /// such tunnel, before the mouth it goes in at, that is open to the sky and its
    /// floor is the ground; one too near under another has no floor of its own
    /// there.
    ///
    /// No rock by the air of a hall is thinner than three tiles about a corner:
    /// where the land, or a higher slab of the roof, cuts a slab or a wall to a
    /// strip, it would hang as posts a tile wide, or stand in the opening as
    /// bars. A roof is raised to the lowest rock over it that two tiles beside
    /// it and beside each other have too, and which they then keep as well; and
    /// over that, or where nothing is hollow yet, a bar with a headroom of air
    /// beside it is a window, its sill the rock it stood on.
    fn drawn(&self, q: i32, r: i32) -> Column {
        let place = self.local(q, r);
        let mut column = self.lies(place);
        let hollow = column.under.iter().any(|floor| floor.bored);
        if !hollow && !self.halls.iter().any(|hall| hall.over(place).is_some()) {
            return column;
        }
        // Read as they are asked for: most rock runs on, and two sides tell.
        let round: [OnceCell<Column>; 6] = Default::default();
        let side = |k: usize| round[k % 6].get_or_init(|| self.lies(self.local(q + DIRECTIONS[k % 6].0, r + DIRECTIONS[k % 6].1)));
        let held = |z: i32| (0..6).any(|k| side(k).rock(z) && side(k + 1).rock(z));
        let by_air = |z: i32| (0..6).any(|k| side(k).under.iter().any(|floor| floor.bored && (floor.spot.level + 1..=floor.roof).contains(&z)));
        let mut over = column.top.level;
        let mut windows = Vec::new();
        for floor in &mut column.under {
            let mut foot = floor.roof;
            if floor.bored {
                foot = (floor.roof..over - THICK).find(|&roof| held(roof + 1)).unwrap_or(floor.roof.max(over - THICK));
                if foot > floor.roof {
                    (floor.roof, floor.lid) = (foot, foot as f64);
                }
            }
            windows.extend(Self::windows(foot, over - THICK, |z| !held(z) && by_air(z)));
            over = floor.spot.level;
        }
        // A wall is looked over from as low as a hall lies beside it.
        if let Some(low) = (0..6).filter(|_| !hollow).flat_map(|k| side(k).under.iter()).filter(|floor| floor.bored).map(|floor| floor.spot.level).min() {
            windows.extend(Self::windows(low, over - THICK, |z| !held(z) && by_air(z)));
        }
        column.under.extend(windows);
        column.under.sort_by_key(|floor| Reverse(floor.spot.level));
        column
    }

    /// The windows in the rock over the level `foot` and up to `most`: each
    /// run of levels there that is `thin`, with a headroom or more of them.
    fn windows(foot: i32, most: i32, thin: impl Fn(i32) -> bool) -> Vec<Floor> {
        let mut windows = Vec::new();
        let mut sill = None;
        for z in foot + 1..=most + 1 {
            match (sill, z <= most && thin(z)) {
                (None, true) => sill = Some(z - 1),
                (Some(level), false) => {
                    if z - 1 - level >= HEADROOM {
                        windows.push(Floor { spot: Spot::land(level as f64), roof: z - 1, lid: (z - 1) as f64, bored: true });
                    }
                    sill = None;
                }
                _ => {}
            }
        }
        windows
    }

    /// The column at a place, any place, as [`Island::dry`] has it at a
    /// tile's middle, but for the thin rock that takes out.
    fn lies(&self, (x, y): (f64, f64)) -> Column {
        let Land { height, walked, slabs } = match self.land((x, y)) {
            Ok(land) => land,
            Err(floor) => return Column { top: Spot::bed(floor), under: Vec::new() },
        };
        let mut top = if walked { Spot::way(height) } else { Spot::land(height) };
        let mut under: Vec<Floor> = Vec::new();
        // Under a brow the ground is the slab's, and what stood here lies
        // beneath it with the slab's foot for its roof, slab over slab.
        for (edge, slab) in slabs.into_iter().map(|(edge, slab)| (Spot::land(edge), Spot::land(slab))) {
            if (edge.level - top.level) as f64 >= SPAN {
                under.insert(0, Floor { spot: top, roof: edge.level - THICK, lid: edge.surface - THICK as f64, bored: false });
                top = slab;
            }
        }
        let mut over = under.last().map_or(top, |land| land.spot);
        // Whether nothing in the rock lies here yet, so a way may be the
        // ground: the first there is, and under no hall.
        let mut whole = true;
        for (floor, air) in self.hollows((x, y)) {
            // The rock over a way may be a level thin where its headroom leaves
            // it no more, and else is as thick as a slab's: over a room where
            // it would not be, no room is.
            let rock = if floor.road { 1 } else { THICK };
            if over.level - floor.level >= HEADROOM + rock {
                let roof = (floor.level + HEADROOM + air.round() as i32).min(over.level - THICK).max(floor.level + HEADROOM);
                let lid = (floor.surface + HEADROOM as f64 + air).min(over.surface - THICK as f64).max(floor.surface + HEADROOM as f64);
                under.push(Floor { spot: floor, roof, lid, bored: true });
                whole = false;
                over = floor;
            } else if floor.road && whole {
                // Open to the air under the lowest slab it has the headroom
                // beneath, where it is the ground, or to the sky; and what
                // lies under the brow it comes out through is roofed by it.
                let stands = under.iter().rposition(|land| land.roof - floor.level >= HEADROOM);
                match stands {
                    Some(k) => under[k].spot = floor,
                    None if top.road => continue,
                    None => top = floor,
                }
                let lower = under.split_off(stands.map_or(0, |k| k + 1)).into_iter().map(|land| Floor { roof: land.roof.min(floor.level - THICK), lid: land.lid.min(floor.surface - THICK as f64), ..land });
                under.extend(lower.filter(|land| land.roof - land.spot.level >= HEADROOM));
                whole = stands.is_none();
                over = under.last().map_or(top, |land| land.spot);
            }
        }
        Column { top, under }
    }

    /// The floors in the rock at a place, highest first, whatever land stands
    /// over them, and how far over its headroom the rock over each begins:
    /// those of the ways there, and of the halls. A way in a hall is ground of
    /// its floor, and where it runs a span's height over that, a span of rock
    /// with the floor beneath; one that crosses higher, under the hall's roof,
    /// is a bridge with that roof over it.
    fn hollows(&self, place: (f64, f64)) -> Vec<(Spot, f64)> {
        let mut ways = Self::beside(&self.burrows, place, ROAD);
        let mut floors = Vec::new();
        let mut high = f64::NEG_INFINITY;
        for hall in &self.halls {
            let Some((lid, over)) = hall.lid(place, &ways, self.seed).zip(hall.over(place)) else { continue };
            high = high.max(lid);
            let land = self.floor(&hall.floor, place);
            let (within, past) = ways.into_iter().partition::<Vec<_>, _>(|&(_, way)| way < over && land - way <= APART);
            ways = past;
            let air = |spot: Spot| (spot, (lid - spot.surface - HEADROOM as f64).max(0.0));
            let on = || within.iter().map(|&(_, way)| way);
            floors.extend(on().map(Spot::way).map(air));
            match on().reduce(f64::min) {
                None => floors.push(air(Spot::land(land))),
                Some(way) if way - land >= SPAN => floors.push((Spot::land(land), way - THICK as f64 - land - HEADROOM as f64)),
                Some(_) => {}
            }
        }
        let arch = |off: f64| ARCH * (1.0 - (off / ROAD) * (off / ROAD));
        floors.extend(ways.into_iter().map(|(off, way)| (Spot::way(way), arch(off).max(high - way - HEADROOM as f64))));
        floors.sort_by(|a, b| b.0.surface.total_cmp(&a.0.surface));
        floors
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

    /// The bouncers of the island beside those of its benches: from the
    /// lowest ground up, one wherever the top of a wall is as far to walk to
    /// from its foot as the cloud says, by the bouncers already laid too, so
    /// two are never laid for one walk. Its foot is ground a way or a throw comes
    /// to, of the open ground or of one hall. The top need not be: what no way comes
    /// to is what a bouncer is for, and it and all that is walked to from there and
    /// back is ground to throw from in its turn.
    fn bounced(&self, walks: &mut Walks, read: &mut Read) -> Vec<(On, Bouncer)> {
        let far = self.cloud.bounds.far;
        let mut walls: Vec<(i32, u64, usize, usize)> = (0..walks.places.len())
            .flat_map(|top| walks.feet(top).map(move |foot| (foot, top)))
            .filter(|&(foot, top)| walks.height(top) - walks.height(foot) >= HIGH_WALL)
            .map(|(foot, top)| (walks.height(foot).round() as i32, common::cover::roll(foot as i32, top as i32, 0).to_bits(), foot, top))
            .collect();
        walls.sort_unstable();
        // The walls looked at, by where they stand: their feet and tops, and
        // whether the walk there was far and no throw was laid.
        let mut looked: HashMap<(i32, i32), Vec<((i32, i32), [f64; 2], bool)>> = HashMap::new();
        let mut laid = Vec::new();
        for (_, _, foot, top) in walls {
            if !walks.common[foot] {
                continue;
            }
            let (tile, heights) = (walks.tile(foot), [walks.height(foot), walks.height(top)]);
            let plot = (tile.0.div_euclid(SPACED), tile.1.div_euclid(SPACED));
            let beside = (-1..=1).flat_map(|dq| (-1..=1).map(move |dr| (plot.0 + dq, plot.1 + dr))).filter_map(|plot| looked.get(&plot)).flatten();
            let by = beside.filter(|(other, at, _)| apart(tile, *other) < SPACED && (0..2).all(|k| (at[k] - heights[k]).abs() < ITS)).map(|&(.., open)| open).reduce(|a, b| a && b);
            if by == Some(false) || by.is_none() && walks.near(top, foot, far) {
                looked.entry(plot).or_default().push((tile, heights, false));
                continue;
            }
            // One laid since a wall beside it was looked at may be near.
            let throw = self.throw(walks, foot, top, read).filter(|_| by.is_none() || !walks.near(top, foot, far));
            looked.entry(plot).or_default().push((tile, heights, throw.is_none()));
            if let Some(bouncer) = throw {
                if !walks.common[top] {
                    walks.spread(std::iter::once(top)).into_iter().for_each(|place| walks.common[place] = true);
                }
                walks.joined[top].push((foot, PACE as u32));
                laid.push((walks.ground(top).on, bouncer));
            }
        }
        laid
    }

    /// The throw up the wall between two places, from the ground at `foot` to
    /// that at `top`: on the line through the two, the shortest that comes up.
    /// None where a bouncer may stand nowhere there: it
    /// stands on ground level with all six tiles round it, so on no ledge
    /// or slope and against no wall, clear of ways, water and flats, with no
    /// stone on it nor on the way it throws, and in a hall under a roof that is
    /// clear of the throw.
    fn throw(&self, walks: &Walks, foot: usize, top: usize, read: &mut Read) -> Option<Bouncer> {
        let (low, high) = (walks.places[foot]?, walks.places[top]?);
        let (ground, of_hall) = (walks.ground(top), match walks.ground(top).on {
            On::Open => None,
            On::Hall(k) => Some(&self.halls[k]),
        });
        let [a, b] = [foot, top].map(|place| walks.tile(place));
        let far = apart(a, b);
        let on = |t: i32| (a.0 + (b.0 - a.0) / far * t, a.1 + (b.1 - a.1) / far * t);
        // Nor where the ground at the top does not go on, or it is too high.
        let past = ground.at(on(far + PACE)).map_or(f64::NEG_INFINITY, |place| walks.height(place));
        if high - low > (self.cloud.bounds.high as i32 - OVERSHOT) as f64 + 1.0 || (past - high).abs() > ITS {
            return None;
        }
        let flat = |tile: (i32, i32)| self.flat(of_hall.map_or(&self.open, |hall| &hall.floor), self.local(tile.0, tile.1));
        let clear = |read: &mut Read, tile: (i32, i32)| flat(tile).is_none() && read.look(ground.on, tile).is_some_and(|footed| !footed.road);
        self.throws((-ACROSS..=far + ACROSS).map(on), [low, high], ground.on, read, clear)
    }

    /// The shortest throw from ground at the one height to ground at the other over a row of
    /// `tiles`, whose bouncer stands on ground level with all six tiles round it, where it is
    /// `clear`.
    fn throws(&self, tiles: impl Iterator<Item = (i32, i32)>, [low, high]: [f64; 2], on_ground: On, read: &mut Read, clear: impl Fn(&mut Read, (i32, i32)) -> bool) -> Option<Bouncer> {
        let across: Vec<((i32, i32), Option<i32>)> = tiles.map(|tile| (tile, read.level(on_ground, tile))).collect();
        // The ground of each, and never a bench between.
        let of = |level: Option<i32>, height: f64| level.filter(|&level| (level as f64 - height).abs() <= ITS);
        (1..=THROWN as usize).flat_map(|far| (0..across.len().saturating_sub(far)).rev().map(move |k| (k, k + far))).find_map(|(k, on)| {
            let ((tile, level), (onto, lands)) = (across[k], across[on]);
            let (level, lands) = (of(level, low)?, of(lands, high)?);
            let levels = lands - level + OVERSHOT;
            if levels <= OVERSHOT + JUMP as i32 || levels > self.cloud.bounds.high.min(throw::MOST) as i32 || apart(tile, onto) > THROWN {
                return None;
            }
            let bouncer = Bouncer { tile, level, onto, levels: levels as u8 };
            let open = clear(read, tile) && near(tile, 1).all(|beside| read.level(on_ground, beside) == Some(level));
            let bare = |(q, r): (i32, i32)| !matches!(on_ground, On::Open) || self.stones(q, r).is_empty();
            (open && self.carries(&bouncer, on_ground, read) && near(tile, 1).chain(self.over(&bouncer)).all(bare)).then_some(bouncer)
        })
    }

    /// The flights to the points nothing else comes to, each from the nearest ground that is come
    /// to and overlooks it: from there one glides to it, whatever the plan had for it. And
    /// from each on to more.
    fn glided(&self, walks: &mut Walks) -> Vec<(usize, At)> {
        let mut flights = Vec::new();
        let mut left: Vec<usize> = (0..self.points().len()).filter(|&i| !walks.comes(self, 0, &self.points()[i])).collect();
        loop {
            let flight = |&i: &usize| {
                let p = &self.points()[i];
                let over = self.points().iter().filter(|other| other.z > p.z + OVER);
                let from = over.filter_map(|other| self.open.ground.launches((p.x, p.y, p.z), (other.x, other.y), self.seed).find(|&(x, y, z)| {
                    walks.about_tile(0, self.cloud.tile_at(x, y), PACE).into_iter().any(|place| walks.common[place] && (walks.height(place) - z).abs() <= ITS)
                }));
                let near = |at: &At| (at.0 - p.x).span(at.1 - p.y);
                Some((i, from.min_by(|a, b| near(a).total_cmp(&near(b)))?))
            };
            let Some((i, from)) = left.iter().find_map(flight) else { return flights };
            let p = &self.points()[i];
            let lands: Vec<usize> = walks.about_tile(0, self.cloud.tile_at(p.x, p.y), 2 * PACE).into_iter().filter(|&place| (walks.height(place) - p.z).abs() <= ITS).collect();
            walks.spread(lands.into_iter()).into_iter().for_each(|place| walks.common[place] = true);
            flights.push((i, from));
            left.retain(|&other| other != i && !walks.comes(self, 0, &self.points()[other]));
        }
    }

    /// The bouncers of the lines that go up by benches, one from each bench to the next, where
    /// the line has the one end and the other begin.
    fn climbed(&self, walks: &mut Walks, read: &mut Read) -> Vec<(On, Bouncer)> {
        let mut laid = Vec::new();
        for &[a, b] in &self.stairs {
            // Square to the cliff between the two, wherever that is nearest the line.
            let middle = self.cloud.tile_at((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
            let reach = ((b.0 - a.0).span(b.1 - a.1) / (2.0 * 3f64.sqrt())).ceil() as i32 + ACROSS;
            let mut feet: Vec<(i32, i32)> = near(middle, reach).collect();
            feet.sort_by_key(|&tile| (apart(tile, middle), tile));
            let rows = feet.into_iter().flat_map(|(q, r)| DIRECTIONS.map(|(dq, dr)| [(q, r), (q + 2 * dq, r + 2 * dr), (q + 3 * dq, r + 3 * dr)]));
            let Some(bouncer) = rows.into_iter().find_map(|row| self.throws(row.into_iter(), [a.2, b.2], On::Open, read, |_, _| true)) else { continue };
            let place = |walks: &Walks, tile: (i32, i32), z: f64| walks.about_tile(0, tile, 2 * PACE).into_iter().find(|&place| (walks.height(place) - z).abs() <= ITS);
            if let Some((foot, top)) = place(walks, bouncer.tile, a.2).zip(place(walks, bouncer.onto, b.2)) {
                walks.joined[top].push((foot, PACE as u32));
                if walks.common[foot] {
                    walks.spread(std::iter::once(top)).into_iter().for_each(|place| walks.common[place] = true);
                }
            }
            laid.push((On::Open, bouncer));
        }
        laid
    }

    /// The tiles the throw of `bouncer` goes over, half a tile at a time, and
    /// those past where it comes down that one who runs on, or a little to a
    /// side of that line, comes to.
    fn over(&self, bouncer: &Bouncer) -> impl Iterator<Item = (i32, i32)> + use<'_> {
        let (from, onto) = (self.local(bouncer.tile.0, bouncer.tile.1), self.local(bouncer.onto.0, bouncer.onto.1));
        let far = (onto.0 - from.0).span(onto.1 - from.1);
        let on = move |along: f64| self.cloud.tile_at(from.0 + (onto.0 - from.0) * along, from.1 + (onto.1 - from.1) * along);
        let steps = (2.0 * far).ceil() as i32;
        (1..=steps).map(move |k| on(k as f64 / steps as f64)).chain((1..=RUNS_ON).flat_map(move |k| near(on(1.0 + k as f64 / far), 1)))
    }

    /// Whether the throw of `bouncer`, on the ground `on`, comes to the
    /// tile it is laid for, under no rock lower than it goes and a body over that: over the tops between the two, one who goes
    /// straight there holds at the wall of each until it is over it, and is at
    /// the last before it is down again. The ground goes on past that a walk,
    /// three tiles wide, so one who runs on is not over another edge.
    fn carries(&self, bouncer: &Bouncer, on: On, read: &mut Read) -> bool {
        let level = bouncer.level;
        let (from, onto) = (self.local(bouncer.tile.0, bouncer.tile.1), self.local(bouncer.onto.0, bouncer.onto.1));
        let far = (onto.0 - from.0).span(onto.1 - from.1);
        let (rises, lasts) = (bouncer.levels as f64, throw::lasts(bouncer.levels as f64));
        let lands = level + bouncer.levels as i32 - OVERSHOT;
        let steps = (2.0 * far).ceil() as usize;
        let over: Vec<(i32, i32)> = self.over(bouncer).collect();
        if over[steps..].iter().any(|&tile| !read.level(on, tile).is_some_and(|top| walked(top, lands))) {
            return false;
        }
        let under = level + bouncer.levels as i32 + HEADROOM;
        if std::iter::once(&bouncer.tile).chain(&over).any(|&tile| read.look(on, tile).is_none_or(|footed| footed.roof < under)) {
            return false;
        }
        let mut ms = 0.0;
        for &tile in &over[..steps] {
            let Some(top) = read.level(on, tile) else { return false };
            // Its ground may run half a level over its level, and the
            // foot's half a level under.
            let over = (top - level) as f64 + 1.0;
            if over > rises {
                return false;
            }
            let (clears, falls) = (lasts - throw::lasts(rises - over), lasts + throw::lasts(rises - over));
            ms = (ms + far / steps as f64 / CARRIED).max(if over > 1.0 { clears } else { 0.0 });
            if ms > falls {
                return false;
            }
        }
        true
    }

    /// The rock it is of, from its shore to its tops.
    pub fn rock(&self) -> Rock {
        self.cloud.biome.rock()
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
    /// a bouncer and nothing beside it, or a crag's boulders
    /// ([`Island::stones`]) and the trees and brush of the wood over it, or of
    /// open ground, at the sites the boulders leave, each by its own hash. A
    /// way is kept clear, water holds nothing, and nothing grows on a
    /// flat, where a bouncer throws or on the sand, nor a tree where the land it would root in is
    /// past a cliff from its tile's.
    pub fn cover_at(&self, q: i32, r: i32, spot: &Spot) -> Cover {
        if spot.road || spot.sea() || spot.water.is_some() {
            return Cover::NONE;
        }
        if let Some(bouncer) = self.bouncer_at(q, r, spot.level) {
            return bouncer;
        }
        let (x, y) = self.local(q, r);
        let cover = self.stones(q, r);
        if self.bare.contains(&(q, r, spot.level)) || spot.level < SOIL || self.flat(&self.open, (x, y)).is_some() {
            return cover;
        }
        let biome::Growth { open, trees, pines, .. } = biome::growth(self.cloud.biome);
        let thick = self.woods.get_or_init(|| self.wooded()).get(&(q, r)).map_or(open, |thick| thick.max(open));
        (0..SITES.len()).fold(cover, |cover, k| {
            let draw = |of: u64| hash_channel_f64(q as i64, r as i64, self.seed ^ draw::GROWTH, 3 * k as u64 + of);
            let growth = if draw(0) >= GROWN * thick {
                return cover;
            } else if draw(1) >= trees {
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

    /// The bouncer that stands on the floor at `level` of the column at (q, r), with
    /// nothing beside it.
    fn bouncer_at(&self, q: i32, r: i32, level: i32) -> Option<Cover> {
        self.bouncers.iter().find(|bouncer| bouncer.tile == (q, r) && bouncer.level == level).map(|bouncer| Cover::NONE.with_bouncer(bouncer.levels))
    }

    /// What stands on the `floor` under the ground at (q, r): a bouncer in a hall and
    /// nothing beside it, or what water has built there, and hung
    /// over it: stalagmites and stalactites in the halls, thick where it drips
    /// and few where it does not, and here and there, far apart under a high
    /// roof, a pillar with its tile to itself. None stands on a way or a landing,
    /// which may have one hung over it, nor by a ledge's edge, where its foot
    /// would come out of the face under it, and none hangs where the roof is low,
    /// nor where it steps up beside it, where its root would come out of the face
    /// over it. None is where a bouncer throws.
    pub fn cover_under(&self, q: i32, r: i32, floor: &Floor) -> Cover {
        if !floor.bored || floor.spot.road {
            return Cover::NONE;
        }
        let place = self.local(q, r);
        let level = floor.spot.level;
        if let Some(bouncer) = self.bouncer_at(q, r, level) {
            return bouncer;
        }
        if self.bare.contains(&(q, r, level)) {
            return Cover::NONE;
        }
        let landing = self.halls.iter().filter(|hall| hall.over(place).is_some()).any(|hall| self.flat(&hall.floor, place).is_some_and(|flat| flat.round() as i32 == level));
        let wet = smoothstep(0.5 + 1.5 * simplex_2d(place.0 / DRIPPING, place.1 / DRIPPING, self.seed ^ noise::DRIPS));
        let share = DRIPS[0] + (DRIPS[1] - DRIPS[0]) * wet;
        // Whether the floor beside it falls away anywhere: the tile one here
        // steps or drops to.
        let edge = OnceCell::new();
        let falls = |(dq, dr): (i32, i32)| {
            let beside = self.dry(q + dq, r + dr);
            let met = beside.tiles().find(|there| there.spot.level <= level + 1 && there.roof > level);
            met.is_some_and(|there| !walked(there.spot.level, level))
        };
        let stands = || !landing && !*edge.get_or_init(|| DIRECTIONS.into_iter().any(falls));
        // Whether a tile beside has rock as high as what hangs here is rooted.
        let roots = |(q, r): (i32, i32)| self.dry(q, r).rock(floor.roof + ROOTED);
        let round = OnceCell::new();
        // What hangs over a slot has its root in that side of the tile and by
        // the two next to it, and over the middle by all of them.
        let hangs = |k: usize| {
            let round = round.get_or_init(|| DIRECTIONS.map(|(dq, dr)| roots((q + dq, r + dr))));
            (0..6).filter(|side| k == 0 || [k + 4, k + 5, k + 6].iter().any(|by| by % 6 == *side)).all(|side| round[side])
        };
        // A pillar stands where its tile's draw is the least of all about it
        // with as much air as one stands in.
        let air = floor.roof - level;
        let lot = |(q, r): (i32, i32)| hash_channel_f64(q as i64, r as i64, self.seed ^ draw::PILLARS, 0);
        let tall = |(q, r): (i32, i32)| self.dry(q, r).under.iter().any(|floor| floor.bored && !floor.spot.road && (SPANNED[0]..=SPANNED[1]).contains(&(floor.roof - floor.spot.level)));
        let least = || near((q, r), LONE).all(|other| other == (q, r) || lot((q, r)) < lot(other) || !tall(other));
        let runs_on = |(q, r): (i32, i32)| self.dry(q, r).tiles().any(|there| there.roof > level && walked(there.spot.level, level));
        if (SPANNED[0]..=SPANNED[1]).contains(&air) && least() && stands() && near((q, r), FOOTED).all(|tile| runs_on(tile) && roots(tile)) {
            return Cover::NONE.with_pillar(0);
        }
        (0..TILE_SLOTS as usize).fold(Cover::NONE, |cover, k| {
            // Two halls may lie in one column: a floor's draws are its own.
            let draw = |of: u64| hash_channel_f64(q as i64, r as i64, self.seed ^ draw::DRIPS ^ ((level as u64) << 32), 2 * k as u64 + of);
            if draw(0) >= share {
                return cover;
            }
            match draw(1) < HUNG {
                true if air >= AIRY && hangs(k) => cover.with_drip(k, true),
                false if stands() => cover.with_drip(k, false),
                _ => cover,
            }
        })
    }

    /// The boulders of the crags on the tile at (q, r): every slot at a crag's core, thinning to none at its edge.
    fn stones(&self, q: i32, r: i32) -> Cover {
        let (x, y) = self.local(q, r);
        let crags = self.cloud.points.iter().filter(|p| p.kind == Kind::Crag);
        let near = crags.map(|p| 1.0 - (p.x - x).span(p.y - y) / p.wide).fold(0.0, f64::max);
        let share = smoothstep((near - SCATTER) / (CRAG_CORE - SCATTER));
        let slots = (0..TILE_SLOTS as usize).filter(|&k| hash_channel_f64(q as i64, r as i64, self.seed ^ draw::BOULDERS, k as u64) < share);
        let cover = slots.fold(Cover::NONE, |cover, k| cover.with_boulder(k));
        if cover.is_empty() { cover } else { cover.with_rock(self.rock()) }
    }

    /// What the ground at a tile is to what might den there: a river's
    /// where one runs near, or the heights, or a range's
    /// where a landing stands high over it near by, or open land.
    pub fn habitat(&self, q: i32, r: i32) -> Habitat {
        let (x, y) = self.local(q, r);
        let level = self.at(q, r).top.level;
        let mut summits = self.points().iter().filter(|p| p.kind == Kind::Landing && p.z - f64::from(level) >= RANGED);
        let waterside = self.water.iter().any(|(&(q, r, _), over)| {
            let (wx, wy) = self.local(q, r);
            over.run != (0.0, 0.0) && (wx - x).span(wy - y) <= WATERSIDE
        });
        if waterside {
            Habitat::River
        } else if level >= HIGH {
            Habitat::Rock
        } else if summits.any(|p| (p.x - x).span(p.y - y) <= RANGE) {
            Habitat::Range
        } else {
            Habitat::Open
        }
    }
}

/// A plot and the eight about it.
fn square((i, j): (i32, i32)) -> impl Iterator<Item = (i32, i32)> {
    (i - 1..=i + 1).flat_map(move |i| (j - 1..=j + 1).map(move |j| (i, j)))
}

/// The tiles within `reach` steps of one.
fn near(tile: (i32, i32), reach: i32) -> impl Iterator<Item = (i32, i32)> {
    (-reach..=reach).flat_map(move |dq| ((-reach).max(-reach - dq)..=reach.min(reach - dq)).map(move |dr| (tile.0 + dq, tile.1 + dr)))
}

/// How many steps two tiles are apart over the grid.
fn apart(a: (i32, i32), b: (i32, i32)) -> i32 {
    let (dq, dr) = (a.0 - b.0, a.1 - b.1);
    dq.abs().max(dr.abs()).max((dq + dr).abs())
}

impl Read<'_> {
    fn new(island: &Island) -> Read<'_> {
        Read { island, tiles: HashMap::new() }
    }

    fn look(&mut self, on: On, (q, r): (i32, i32)) -> Option<Footed> {
        let island = self.island;
        *self.tiles.entry((on, (q, r))).or_insert_with(|| {
            let floor = match on {
                On::Open => island.at(q, r).tiles().next(),
                On::Hall(k) => {
                    let (hall, place) = (&island.halls[k], island.local(q, r));
                    hall.over(place)?;
                    let floor = island.floor(&hall.floor, place);
                    island.at(q, r).under.into_iter().find(|under| under.bored && (under.spot.surface - floor).abs() <= ITS)
                }
            };
            let Floor { spot, roof, .. } = floor?;
            (!spot.sea() && spot.water.is_none()).then_some(Footed { level: spot.level, roof, road: spot.road })
        })
    }

    fn level(&mut self, on: On, tile: (i32, i32)) -> Option<i32> {
        self.look(on, tile).map(|footed| footed.level)
    }

    /// Whether one walks from the ground `on` at a place of the lattice over the tiles
    /// to that on `to` at the place the `k`th way from it, down any drop and up no
    /// more than a jump, under whatever rock is there.
    fn goes(&mut self, on: On, tile: (i32, i32), k: usize, to: On) -> bool {
        let at = |far: i32| (tile.0 + DIRECTIONS[k].0 * far, tile.1 + DIRECTIONS[k].1 * far);
        let (Some(from), Some(onto)) = (self.look(on, tile), self.look(to, at(PACE))) else { return false };
        let mut here = from.level;
        for far in 1..=PACE {
            let (q, r) = at(far);
            let met = self.island.at(q, r).tiles().find(|there| there.spot.level - here <= JUMP as i32 && !there.spot.sea() && there.roof > here.max(there.spot.level)).map(|there| there.spot.level);
            let Some(level) = met else { return false };
            here = level;
        }
        here == onto.level
    }
}

impl Walks {
    fn of(island: &Island, read: &mut Read) -> Self {
        let shore = || island.cloud.shore.iter().map(|&(x, y)| island.cloud.tile_at(x, y));
        let span = |of: fn((i32, i32)) -> i32| (shore().map(of).min().unwrap_or(0), shore().map(of).max().unwrap_or(0));
        let ((lq, hq), (lr, hr)) = (span(|tile| tile.0), span(|tile| tile.1));
        let mut grounds = vec![Lattice { on: On::Open, low: (lq, lr), wide: ((hq - lq) / PACE + 1, (hr - lr) / PACE + 1), first: 0 }];
        for (k, hall) in island.halls.iter().enumerate() {
            let tiles = || hall.chambers.iter().flat_map(|chamber| {
                let (q, r) = island.cloud.tile_at(chamber.landing.x, chamber.landing.y);
                let reach = (2.0 * chamber.wide / 3f64.sqrt()).ceil() as i32 + PACE;
                [(q - reach, r - reach), (q + reach, r + reach)]
            });
            // On the open ground's lattice, so one place lies over another.
            let of = |axis: fn((i32, i32)) -> i32, low: i32| {
                let (from, to) = (tiles().map(axis).min().unwrap_or(low), tiles().map(axis).max().unwrap_or(low));
                let from = (from - low).div_euclid(PACE);
                (low + PACE * from, (to - low).div_euclid(PACE) - from + 1)
            };
            let ((lq, wide), (lr, deep)) = (of(|tile| tile.0, lq), of(|tile| tile.1, lr));
            let first = grounds.last().map_or(0, |last| last.first + last.count());
            grounds.push(Lattice { on: On::Hall(k), low: (lq, lr), wide: (wide, deep), first });
        }
        let land = |tile: (i32, i32)| match island.grown.get(&tile) {
            Some(column) => (!column.top.sea()).then_some(column.top.surface),
            None => island.brow(island.local(tile.0, tile.1)),
        };
        let mut height = |on: On, tile: (i32, i32)| match on {
            On::Open => land(tile),
            On::Hall(_) => read.level(on, tile).map(f64::from),
        };
        let mut places: Vec<Option<f64>> = Vec::new();
        for ground in &grounds {
            places.extend((ground.first..ground.first + ground.count()).map(|place| height(ground.on, ground.tile(place))));
        }
        let mut walks = Walks { grounds, from: Vec::new(), strides: Vec::new(), joined: vec![Vec::new(); places.len()], common: Vec::new(), settled: Vec::new(), searches: 0, ahead: Vec::new(), places };
        for place in 0..walks.places.len() {
            let mut from = 0;
            for k in (0..6).filter(|_| walks.places[place].is_some()) {
                let (here, (q, r), on) = (walks.height(place), walks.tile(place), walks.ground(place).on);
                let Some(there) = walks.beside(place, k).and_then(|side| walks.places[side]) else { continue };
                let steps = here - there <= ITS || here - there <= JUMP as f64 * PACE as f64 && {
                    let (dq, dr) = DIRECTIONS[k];
                    let mut last = Some(here);
                    (1..PACE).map(|far| (q + far * dq, r + far * dr)).map(Some).chain([None]).all(|tile| {
                        let next = tile.map_or(Some(there), |tile| height(on, tile));
                        std::mem::replace(&mut last, next).zip(next).is_some_and(|(up, down)| up - down <= ITS)
                    })
                };
                from |= u8::from(steps) << k;
            }
            walks.from.push(from);
        }
        // Where a hall is open at a side one walks out of it there, or in: where the land the
        // place is told by is there, and not hollowed out from under.
        let open = walks.places.len().min(walks.grounds[0].count());
        for place in (open..walks.places.len()).filter(|&place| walks.places[place].is_some()).collect::<Vec<_>>() {
            let (tile, on) = (walks.tile(place), walks.ground(place).on);
            for k in 0..6 {
                let beside = (tile.0 + PACE * DIRECTIONS[k].0, tile.1 + PACE * DIRECTIONS[k].1);
                let mut stands = |side: usize| walks.places[side].zip(read.level(On::Open, beside)).is_some_and(|(height, level)| (height - f64::from(level)).abs() <= ITS);
                let Some(side) = walks.grounds[0].at(beside).filter(|&side| stands(side)) else { continue };
                if read.goes(on, tile, k, On::Open) {
                    walks.joined[side].push((place, PACE as u32));
                }
                if read.goes(On::Open, beside, (k + 3) % 6, on) {
                    walks.joined[place].push((side, PACE as u32));
                }
            }
        }
        // The ways, a place to every few tiles of them, one to all that part from one
        // another there. One steps off a way wherever the land beside it is no more than a
        // jump from its height.
        let mut nodes: HashMap<[u64; 3], usize> = HashMap::new();
        for way in &island.ways {
            let mut last: Option<(usize, At)> = None;
            let legs = way.windows(2).flat_map(|leg| {
                let ((ax, ay, az), (bx, by, bz)) = (leg[0], leg[1]);
                let steps = ((bx - ax).span(by - ay) / PACE as f64).ceil().max(1.0) as i32;
                (1..steps).map(move |k| k as f64 / steps as f64).map(move |on| (ax + (bx - ax) * on, ay + (by - ay) * on, az + (bz - az) * on)).chain([leg[1]])
            });
            for (x, y, z) in way.first().copied().into_iter().chain(legs) {
                let node = *nodes.entry([x, y, z].map(f64::to_bits)).or_insert_with(|| {
                    let tile = island.cloud.tile_at(x, y);
                    let node = walks.joined.len();
                    walks.strides.push(tile);
                    walks.joined.push(Vec::new());
                    // One steps off it to the open ground where it is in the open itself, or where
                    // that is walked to from under a brow, and to a hall's floor inside that.
                    let open = land(tile).is_some_and(|land| (land - z).abs() <= ITS);
                    let inside = |ground: usize| if ground == 0 { open } else { island.halls[ground - 1].over((x, y)).is_some() };
                    let mouth = (x, y, z) == way[0] && !open;
                    for ground in (0..walks.grounds.len()).filter(|&ground| inside(ground) || ground == 0 && mouth) {
                        for place in walks.about_tile(ground, tile, (ROAD + SHOULDER).ceil() as i32) {
                            let steps = || {
                                let (q, r) = walks.tile(place);
                                let (px, py) = island.local(q, r);
                                island.trodden((x, y, z), (px, py, walks.height(place)))
                            };
                            if (walks.height(place) - z).abs() <= ITS && (ground > 0 || open || steps()) {
                                let far = apart(walks.tile(place), tile).max(1) as u32;
                                walks.joined[node].push((place, far));
                                walks.joined[place].push((node, far));
                            }
                        }
                    }
                    node
                });
                if let Some((before, at)) = last.filter(|&(_, at)| island.trodden(at, (x, y, z))) {
                    let far = (at.0 - x).span(at.1 - y).ceil() as u32;
                    walks.joined[node].push((before, far));
                    walks.joined[before].push((node, far));
                }
                last = Some((node, (x, y, z)));
            }
        }
        walks.settled = vec![0; walks.joined.len()];
        walks.common = vec![false; walks.joined.len()];
        // From where the line to the shore comes down to it, the last of it that is dry: all else
        // is come to from there.
        let dry = |&&(x, y, _): &&At| land(island.cloud.tile_at(x, y)).is_some();
        let tree: Vec<usize> = island.ways.last().and_then(|way| way.iter().rev().find(dry)).into_iter().filter_map(|&(x, y, z)| nodes.get(&[x, y, z].map(f64::to_bits)).copied()).collect();
        for node in walks.spread(tree.into_iter()) {
            walks.common[node] = true;
        }
        walks
    }

    /// The ground a place is on.
    fn ground(&self, place: usize) -> &Lattice {
        match self.grounds.iter().skip(1).rev().find(|ground| place >= ground.first) {
            Some(hall) => hall,
            None => &self.grounds[0],
        }
    }

    fn tile(&self, node: usize) -> (i32, i32) {
        match node.checked_sub(self.places.len()) {
            Some(stride) => self.strides[stride],
            None => self.ground(node).tile(node),
        }
    }

    /// The height of the ground at a place, under everything where there is none.
    fn height(&self, place: usize) -> f64 {
        self.places[place].unwrap_or(f64::NEG_INFINITY)
    }

    /// The place beside one on its ground, the `k`th way round.
    fn beside(&self, place: usize, k: usize) -> Option<usize> {
        let ground = if self.grounds.get(1).is_none_or(|hall| place < hall.first) { &self.grounds[0] } else { self.ground(place) };
        let at = (place - ground.first) as i32;
        let (i, j) = (at / ground.wide.1 + DIRECTIONS[k].0, at % ground.wide.1 + DIRECTIONS[k].1);
        ((0..ground.wide.0).contains(&i) && (0..ground.wide.1).contains(&j)).then_some(ground.first + (i * ground.wide.1 + j) as usize)
    }

    /// The places of a ground, by its count, within `reach` tiles of one, the
    /// nearest first.
    fn about_tile(&self, ground: usize, tile: (i32, i32), reach: i32) -> Vec<usize> {
        let ground = &self.grounds[ground];
        let (i, j) = ((tile.0 - ground.low.0).div_euclid(PACE), (tile.1 - ground.low.1).div_euclid(PACE));
        let rings = reach / PACE + 1;
        let within = (i - rings..=i + rings).flat_map(|i| (j - rings..=j + rings).map(move |j| (i, j))).filter(|(i, j)| (0..ground.wide.0).contains(i) && (0..ground.wide.1).contains(j));
        let mut places: Vec<usize> = within.map(|(i, j)| ground.first + (i * ground.wide.1 + j) as usize).filter(|&place| apart(ground.tile(place), tile) <= reach).collect();
        places.sort_by_key(|&place| (apart(ground.tile(place), tile), place));
        places
    }

    /// The places at the foot of the walls of one: beside it, lower, and no
    /// climb from there on foot; and past such a one where the wall falls on.
    fn feet(&self, top: usize) -> impl Iterator<Item = usize> + '_ {
        // A stride of a way is no place a wall stands at.
        let stands = self.places.get(top).is_some_and(Option::is_some);
        let walls = (0..6).filter(move |&k| stands && self.from[top] >> k & 1 == 0);
        walls.flat_map(move |k| {
            let foot = self.beside(top, k).filter(|&foot| self.places[foot].is_some());
            let past = foot.and_then(|foot| self.beside(foot, k).filter(|&past| self.places[past].is_some() && self.height(foot) - self.height(past) > ITS));
            foot.into_iter().chain(past)
        })
    }

    /// All that is come to there and back from some, the nearest first.
    fn spread(&self, some: impl Iterator<Item = usize>) -> Vec<usize> {
        let mut come: Vec<usize> = some.collect();
        let mut seen = vec![false; self.joined.len()];
        come.iter().for_each(|&node| seen[node] = true);
        let mut next = 0;
        while let Some(&node) = come.get(next) {
            next += 1;
            let back = |side: usize| self.joined[side].iter().any(|&(other, _)| other == node);
            let mut sides: Vec<usize> = self.joined[node].iter().map(|&(side, _)| side).filter(|&side| back(side)).collect();
            if node < self.places.len() {
                sides.extend((0..6).filter(|&k| self.from[node] >> k & 1 == 1).filter_map(|k| self.beside(node, k).filter(|&side| self.from[side] >> ((k + 3) % 6) & 1 == 1)));
            }
            for side in sides {
                if !std::mem::replace(&mut seen[side], true) {
                    come.push(side);
                }
            }
        }
        come
    }

    /// Whether the point `p` stands on a ground, by its count, that is come to.
    fn comes(&self, island: &Island, ground: usize, p: &Point) -> bool {
        let middle = island.cloud.tile_at(p.x, p.y);
        self.about_tile(ground, middle, 2 * PACE).into_iter().any(|place| self.common[place] && (self.height(place) - p.z).abs() <= ITS)
    }

    /// Whether it is less than `far` tiles to walk to `top` from `foot`.
    fn near(&mut self, top: usize, foot: usize, far: u32) -> bool {
        self.searches += 1;
        let mut ahead = std::mem::take(&mut self.ahead);
        ahead.iter_mut().for_each(Vec::clear);
        ahead.resize(far as usize, Vec::new());
        ahead[0].push(top);
        let at = self.tile(foot);
        let mut come = false;
        'search: for gone in 0..far {
            while let Some(node) = ahead[gone as usize].pop() {
                if std::mem::replace(&mut self.settled[node], self.searches) == self.searches {
                    continue;
                }
                if node == foot {
                    come = true;
                    break 'search;
                }
                let steps = (0..6).filter(|&k| node < self.places.len() && self.from[node] >> k & 1 == 1).filter_map(|k| self.beside(node, k)).map(|side| (side, PACE as u32));
                for (side, step) in steps.chain(self.joined[node].iter().copied()) {
                    let on = gone + step;
                    if self.settled[side] != self.searches && on + (apart(self.tile(side), at) as u32) < far {
                        ahead[on as usize].push(side);
                    }
                }
            }
        }
        self.ahead = ahead;
        come
    }
}

/// Whether a way at `height` over the flat of `p` is a bank across it: too
/// high to jump up to, and too low to be a span with the flat open beneath.
fn banked(p: &Point, height: f64) -> bool {
    (JUMP as f64..SPAN).contains(&(height - p.z))
}

/// Legs by the buckets they reach, each as far to either side as a way is wide.
fn bucketed(legs: Vec<[Site; 2]>) -> HashMap<(i32, i32), Vec<[Site; 2]>> {
    let mut found: HashMap<(i32, i32), Vec<[Site; 2]>> = HashMap::new();
    for [a, b] in legs {
        for bx in bucket(a.x.min(b.x) - ROAD)..=bucket(a.x.max(b.x) + ROAD) {
            for by in bucket(a.y.min(b.y) - ROAD)..=bucket(a.y.max(b.y) + ROAD) {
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

/// The line of a way from `a` to `b`, each a place and a height, as long as
/// `need`, in tiles: straight where they stand so far apart, else in legs that swing to either side of the line
/// between them by turns, as far as makes the way long enough. A turn
/// stands no further out than `kept` lets it, and there is none where that
/// leaves no way long enough. Each `shape` under
/// [`SHAPES`] is another such way: swung first to the other side, or in
/// more legs.
fn climb(a: At, b: At, shape: usize, need: f64, kept: impl Fn((f64, f64)) -> (f64, f64)) -> Option<Vec<At>> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let far = dx.span(dy).max(1e-9);
    if need <= far {
        return Some(vec![a, b]);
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
    if SLACK * whole < need {
        return None;
    }
    let mut gone = 0.0;
    let mut way = vec![a];
    for leg in turns.windows(2) {
        gone += (leg[1].0 - leg[0].0).span(leg[1].1 - leg[0].1);
        way.push((leg[1].0, leg[1].1, a.2 + (b.2 - a.2) * gone / whole));
    }
    // It ends on `b` to the bit, whatever the sums came to.
    way.pop();
    way.push(b);
    Some(way)
}

/// The line from `a` to `b` that goes round the higher of them at `radius`,
/// `left` about or right, as far as makes it as long as `need`, and in to
/// it from there. None where it need not, or would go all the way round.
fn rounded(a: At, b: At, left: bool, radius: f64, need: f64, kept: impl Fn((f64, f64)) -> (f64, f64)) -> Option<Vec<At>> {
    let (low, high) = if a.2 <= b.2 { (a, b) } else { (b, a) };
    let (dx, dy) = (low.0 - high.0, low.1 - high.1);
    let far = dx.span(dy);
    let turn = (need - far) / radius;
    if far < 1.3 * radius || turn <= 0.0 || turn > 1.7 * PI {
        return None;
    }
    let toward = dy.angle(dx);
    let legs = (turn / (PI / 7.0)).ceil().max(2.0) as usize;
    let sweep = if left { turn.max(PI / 5.0) } else { -turn.max(PI / 5.0) };
    let round = (0..=legs).map(|k| toward + sweep * k as f64 / legs as f64).map(|at| kept((high.0 + radius * at.cosine(), high.1 + radius * at.sine())));
    let places: Vec<(f64, f64)> = std::iter::once(flat(low)).chain(round).chain([flat(high)]).collect();
    let whole = long(&places);
    if SLACK * whole < need {
        return None;
    }
    let mut gone = 0.0;
    let mut line = vec![low];
    for leg in places.windows(2) {
        gone += long(leg);
        line.push((leg[1].0, leg[1].1, low.2 + (high.2 - low.2) * gone / whole));
    }
    line.pop();
    line.push(high);
    if a.2 > b.2 {
        line.reverse();
    }
    Some(line)
}

/// Whether the ground is a line's own all along it, `steps` being what is made of that: none of
/// `grounds` that lies anywhere else than it does, by more than a jump, has a place of it or
/// comes as near as a way is wide, and where several have a place it is the highest's. And
/// between a bench and the next, where the ground is the nearer one's, nothing is nearer: no
/// ground, and no line of those `laid`.
fn stands_clear<'a>(steps: &[Terrace], seed: u64, laid: &[Vec<At>], grounds: impl Iterator<Item = &'a Point> + Clone) -> bool {
    let places = |a: (f64, f64), b: (f64, f64)| {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let count = dx.span(dy).ceil().max(1.0);
        (0..=count as usize).map(move |k| k as f64 / count).map(move |on| (a.0 + dx * on, a.1 + dy * on))
    };
    let far = |p: &Point, (x, y): (f64, f64)| (p.x - x).span(p.y - y) - p.wide;
    // One comes down on a bench out of a throw, a tile to either side of where it was for.
    let room = if steps.iter().any(|step| !step.slope.is_empty()) { ROAD } else { ASIDE };
    let on = runs(steps, seed).iter().all(|run| {
        places((run.from.x, run.from.y), (run.to.x, run.to.y)).all(|at| {
            let height = run.by(at.0, at.1).z;
            let other = |z: f64| (z - height).abs() > JUMP as f64;
            match grounds.clone().filter(|p| far(p, at) <= 0.0).map(|p| p.z).reduce(f64::max) {
                Some(top) => !other(top),
                None => grounds.clone().all(|p| far(p, at) > room || !other(p.z)),
            }
        })
    });
    on && steps.windows(2).filter(|pair| pair[0].slope.is_empty()).all(|pair| {
        let (end, start) = (pair[0].path[pair[0].path.len() - 1], pair[1].path[0]);
        // One is thrown straight on, off the one and along the other.
        let (off, onto) = (pair[0].path[pair[0].path.len().saturating_sub(2)], pair[1].path[1.min(pair[1].path.len() - 1)]);
        let straight = |a: (f64, f64), b: (f64, f64), c: (f64, f64)| a == b || b == c || parting(b, c, (2.0 * b.0 - a.0, 2.0 * b.1 - a.1)) < 0.5;
        // As far as that is on the ground itself, and not in the plan.
        let [from, to, past] = [end, start, onto].map(|at| unstrayed(at, seed));
        let long = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).span(a.1 - b.1) >= THROWS;
        straight(off, end, start) && straight(end, start, onto) && long(from, to) && long(to, past) && places(end, start).all(|at| {
            let own = (at.0 - end.0).span(at.1 - end.1).min((at.0 - start.0).span(at.1 - start.1));
            let same = |z: f64| [pair[0].z, pair[1].z].iter().any(|height| (z - height).abs() <= JUMP as f64);
            grounds.clone().all(|p| same(p.z) || far(p, at) > own + ROAD)
                && laid.iter().flat_map(|line| line.windows(2)).all(|leg| off_leg(at, flat(leg[0]), flat(leg[1])).0 > own + ROAD)
        })
    })
}

/// Whether a `line` of the tree lies clear of those `laid` and of itself: no two cross,
/// whatever their heights, and none comes nearer another than both are wide but where the
/// one leaves the other.
fn aside(line: &[At], laid: &[Vec<At>]) -> bool {
    let apart = |one: &[At], other: &[At]| {
        let (a, b, c, d) = (flat(one[0]), flat(one[1]), flat(other[0]), flat(other[1]));
        // Two legs from one place part at once, and one that leaves another along
        // it goes well across it.
        for (at, to, toward, on) in [(a, b, c, d), (a, b, d, c), (b, a, c, d), (b, a, d, c)] {
            if at == toward {
                return parting(at, to, on) > 0.6;
            }
        }
        for (at, to) in [(a, b), (b, a)] {
            if off_leg(at, c, d).0 < 1e-6 {
                return parting(at, to, c).min(parting(at, to, d)) > 0.6;
            }
        }
        legs_apart(a, b, c, d) > ASIDE
    };
    line.windows(2).enumerate().all(|(k, leg)| line.windows(2).skip(k + 1).all(|other| apart(leg, other)))
        && line.windows(2).all(|leg| laid.iter().flat_map(|other| other.windows(2)).all(|other| apart(leg, other)))
}

/// How far apart two legs from `at`, toward `a` and toward `b`, are a tile out.
fn parting(at: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let out = |end: (f64, f64)| {
        let far = (end.0 - at.0).span(end.1 - at.1).max(1e-9);
        ((end.0 - at.0) / far, (end.1 - at.1) / far)
    };
    let (u, v) = (out(a), out(b));
    (u.0 - v.0).span(u.1 - v.1)
}

/// How near the leg from `a` to `b` comes to the leg from `c` to `d`.
fn legs_apart(a: (f64, f64), b: (f64, f64), c: (f64, f64), d: (f64, f64)) -> f64 {
    if crossing(a, b, c, d).is_some() {
        return 0.0;
    }
    [off_leg(a, c, d), off_leg(b, c, d), off_leg(c, a, b), off_leg(d, a, b)].into_iter().map(|(far, _)| far).fold(f64::INFINITY, f64::min)
}

/// A level stretch of a line of the tree: its height, the places it runs
/// through, and those the slope on to the next runs through, none past the last.
struct Terrace {
    z: f64,
    path: Vec<(f64, f64)>,
    slope: Vec<(f64, f64)>,
}

impl Terrace {
    fn middle(&self) -> At {
        let (x, y) = part(&self.path, long(&self.path) / 2.0, f64::INFINITY)[0];
        (x, y, self.z)
    }
}

/// The part of a line between two lengths along it, its turns with it.
fn part(line: &[(f64, f64)], from: f64, to: f64) -> Vec<(f64, f64)> {
    let mut places = Vec::new();
    let mut gone = 0.0;
    for leg in line.windows(2) {
        let far = long(leg);
        let at = |on: f64| (leg[0].0 + (leg[1].0 - leg[0].0) * on / far.max(1e-9), leg[0].1 + (leg[1].1 - leg[0].1) * on / far.max(1e-9));
        if places.is_empty() && from <= gone + far {
            places.push(at((from - gone).max(0.0)));
        }
        if !places.is_empty() && to <= gone + far {
            places.push(at((to - gone).max(0.0)));
            return places;
        }
        if !places.is_empty() {
            places.push(leg[1]);
        }
        gone += far;
    }
    let last = line[line.len() - 1];
    places.push(last);
    places
}

/// The terraces a line of the tree climbs by, from the one its first place stands
/// on to the one its last does, each about [`PLATFORM`] over the last with a slope
/// to walk between, and level at its ends as far as `flats` say.
fn terraces(line: &[At], flats: [f64; 2], seed: u64) -> Vec<Terrace> {
    let places: Vec<(f64, f64)> = line.iter().copied().map(flat).collect();
    let (whole, from, to) = (long(&places), line[0].2, line[line.len() - 1].2);
    let steps = ((to - from).abs() / PLATFORM).round().max(1.0) as usize;
    let slope = ((to - from).abs() / steps as f64 / WALKED).max(2.0).min(whole / steps as f64);
    let level = (whole - slope * steps as f64).max(0.0);
    let share = (level / (flats[0] + flats[1])).min(1.0);
    let spare = level - share * (flats[0] + flats[1]);
    let draw = |k: usize| 0.4 + hash_channel_f64(places[0].0.to_bits() as i64, places[places.len() - 1].1.to_bits() as i64, seed ^ draw::LINES, k as u64);
    let between: f64 = (1..steps).map(draw).sum();
    let long = |k: usize| match k {
        0 => flats[0] * share + if steps == 1 { spare / 2.0 } else { 0.0 },
        _ if k == steps => flats[1] * share + if steps == 1 { spare / 2.0 } else { 0.0 },
        _ => spare * draw(k) / between,
    };
    let mut at = 0.0;
    (0..=steps).map(|k| {
        let (start, end) = (at, at + long(k));
        at = end + slope;
        let last = k == steps;
        let mut path = part(&places, start, if last { f64::INFINITY } else { end });
        if k == 0 {
            path[0] = places[0];
        }
        Terrace { z: if last { to } else { from + (to - from) * k as f64 / steps as f64 }, path, slope: if last { Vec::new() } else { part(&places, end, at) } }
    }).collect()
}

/// The benches of a line that is climbed by so many `throws`, a cliff between each two:
/// the first and the last at the heights of its ends, and level there as far as `flats` say.
fn stair(line: &[At], throws: usize, flats: [f64; 2]) -> Vec<Terrace> {
    let places: Vec<(f64, f64)> = line.iter().copied().map(flat).collect();
    let (from, to) = (line[0].2, line[line.len() - 1].2);
    let last = long(&places) - flats[1];
    let apart = (last - flats[0]) / throws as f64;
    let gap = CLIFF.min(apart / 2.0);
    (0..=throws).map(|k| {
        let at = |end: f64| flats[0] + k as f64 * apart + end * (apart - gap) / 2.0;
        let path = part(&places, if k == 0 { 0.0 } else { at(-1.0) }, if k == throws { f64::INFINITY } else { at(1.0) });
        Terrace { z: if k == throws { to } else { from + (to - from) * k as f64 / throws as f64 }, path, slope: Vec::new() }
    }).collect()
}

/// The ground of a line's terraces and of the slopes between them.
fn runs(steps: &[Terrace], seed: u64) -> Vec<Run> {
    let mut runs = Vec::new();
    for (k, step) in steps.iter().enumerate() {
        runs.extend(step.path.windows(2).map(|leg| Run::level(leg[0], leg[1], step.z)));
        let Some(next) = steps.get(k + 1).filter(|_| !step.slope.is_empty()) else { continue };
        let pass = PASS[0] + (PASS[1] - PASS[0]) * hash_channel_f64(step.slope[0].0.to_bits() as i64, step.slope[0].1.to_bits() as i64, seed ^ draw::LINES, 0);
        let mut slope = Slope { gone: 0.0, whole: long(&step.slope), from: step.z, to: next.z, pass };
        for leg in step.slope.windows(2) {
            runs.push(Run { slope: Some(slope), ..Run::level(leg[0], leg[1], step.z) });
            slope.gone += long(leg);
        }
    }
    runs
}

/// The line its terraces and the slopes between them make, each place at the
/// height it is walked at, the middles another may leave from among them.
fn told(steps: &[Terrace]) -> Vec<At> {
    let mut line: Vec<At> = Vec::new();
    for (k, step) in steps.iter().enumerate() {
        let half = long(&step.path) / 2.0;
        line.extend(part(&step.path, 0.0, half).into_iter().chain(part(&step.path, half, f64::INFINITY)).map(|(x, y)| (x, y, step.z)));
        let Some(next) = steps.get(k + 1) else { break };
        let whole = long(&step.slope).max(1e-9);
        let turns = 1..step.slope.len().saturating_sub(1);
        line.extend(turns.map(|j| (step.slope[j], long(&step.slope[..=j]) / whole)).map(|((x, y), on)| (x, y, step.z + (next.z - step.z) * on)));
    }
    line.dedup_by_key(|at| flat(*at));
    line
}

/// A landing that is joined to the rest by a tunnel or not at all: the hall it is in, none
/// where it is on the open ground, its chamber, and the place among all there are to join,
/// the trees and then the chambers, of the one it is or is of.
struct Room {
    hall: Option<usize>,
    chamber: Chamber,
    by: usize,
}

/// Of which tree the ground about a run is, whether that is flown to, and the middle of the
/// landing whose it is, none where it is a line's.
#[derive(Clone, Copy)]
struct Whose {
    tree: usize,
    flown: bool,
    middle: Option<(f64, f64)>,
}

/// What stands over a place in the plan: the height of the ground there ([`solid`]), that of the
/// nearest plateau, how far off the nearest line of the tree is, and which of the ground's runs
/// is the point of the tree whose own ground it is.
#[derive(Clone, Copy)]
struct Overhead {
    land: f64,
    first: f64,
    line: f64,
    of: Option<u32>,
    /// The run whose ground it is, and whose that is, where it lies level under the open sky.
    whose: Option<(u32, Whose)>,
    /// How far in from the shore.
    shore: f64,
}

/// What a tunnel may be at a place: on the ground of the landing it comes up to or in a cutting
/// there, in the rock, and open to the sky on land that is come to, in a cutting maybe, through
/// the ground of the point `of`.
#[derive(Clone, Copy, Default)]
struct May {
    own: bool,
    rock: bool,
    open: bool,
    of: Option<u32>,
}

/// How far a tunnel has got, from its landing outward: on that one's ground, in the rock or
/// out under the sky; and whose ground it has cut through since.
type Got = (u8, Option<u32>);

/// A place under ground a tunnel may lead to, and which of all there are to join it is of.
#[derive(Clone, Copy)]
struct Goal {
    at: At,
    by: usize,
}

/// A step of a tunnel as it is looked for: its place on the lattice, how high, the way it was
/// come to, none of the six at the first, and how far it has got.
type Step = ((i32, i32), i32, usize, Got);

/// The tunnels as they are bored through the finished `ground` to join the `rooms` to the rest:
/// those laid, and what of all there is to join is joined.
///
/// A tunnel is the fewest steps there are from its landing to a place of what that is not joined
/// to ([`Bores::bored`]): over a lattice laid from the landing, by [`BORE`], each no steeper than
/// [`CLIMBS`] and past the first a sixth of a turn from the last at the most. So one that has to
/// climb more than it has the way for goes round and comes over itself, and none is told to.
struct Bores<'a> {
    ground: &'a Ground,
    /// Whose the ground about each run is.
    whose: &'a [Option<Whose>],
    seed: u64,
    rooms: &'a [Room],
    halls: &'a [Hall],
    laid: Vec<Vec<At>>,
    /// The legs of those by the plots they run in or beside ([`Bores::plot`]).
    legs: HashMap<(i32, i32), Vec<[At; 2]>>,
    /// The first of all that each tree, and past those each chamber, is joined to: what is of the
    /// first tree is come to.
    with: Vec<usize>,
    /// Where a tunnel may lead under ground, by the plot that lies in: along those laid and to the
    /// floors of the halls.
    goals: HashMap<(i32, i32), Vec<Goal>>,
    /// About where it may, on open ground too: a place, how far about it, how far over and under,
    /// and of which that is.
    known: Vec<(At, [f64; 2], usize)>,
    /// The rooms no tunnel was found from, each with the places of the lattice that were looked at
    /// and how high: as what is laid only grows, none is until there is a goal by them.
    shut: HashMap<usize, HashSet<((i32, i32), i32)>>,
}

impl<'a> Bores<'a> {
    fn new(ground: &'a Ground, whose: &'a [Option<Whose>], seed: u64, rooms: &'a [Room], halls: &'a [Hall]) -> Self {
        Bores { ground, whose, seed, rooms, halls, laid: Vec::new(), legs: HashMap::new(), with: Vec::new(), goals: HashMap::new(), known: Vec::new(), shut: HashMap::new() }
    }

    /// The plot of the plan a place is in.
    fn plot((x, y): (f64, f64)) -> (i32, i32) {
        ((x / PLOT).floor() as i32, (y / PLOT).floor() as i32)
    }

    /// Where a third of a step of the lattice about a landing lies.
    fn third((x, y): (f64, f64), (i, j): (i32, i32)) -> (f64, f64) {
        (x + BORE / 3.0 * (i as f64 + j as f64 / 2.0), y + BORE / 3.0 * ROW * j as f64)
    }

    /// Where a place of that lattice lies.
    fn place(about: (f64, f64), (a, b): (i32, i32)) -> (f64, f64) {
        Self::third(about, (3 * a, 3 * b))
    }

    /// The places of that lattice within `reach` tiles of one.
    fn near(about: (f64, f64), (x, y): (f64, f64), reach: f64) -> impl Iterator<Item = (i32, i32)> {
        let b = ((y - about.1) / (BORE * ROW)).round() as i32;
        let a = ((x - about.0) / BORE - b as f64 / 2.0).round() as i32;
        near((a, b), (reach / (BORE * ROW)) as i32 + 2).filter(move |&at| {
            let (px, py) = Self::place(about, at);
            (px - x).span(py - y) <= reach
        })
    }

    fn column(&self, (x, y): (f64, f64)) -> Overhead {
        let (px, py) = strayed((x, y), self.seed);
        let by = self.ground.by(px, py);
        let (land, first) = (solid(&by), by.first().map_or(f64::NEG_INFINITY, |stood| stood.z));
        Overhead {
            land,
            first,
            whose: by.first().and_then(|stood| Some((stood.run, (*self.whose.get(stood.run as usize)?)?))).filter(|_| (land - first).abs() <= 1.0 && !browed(&by, land)),
            line: off_line(&by),
            of: by.iter().find(|stood| stood.tree && !stood.line && stood.far <= 0.0).map(|stood| stood.run),
            shore: by.coast.map_or(f64::INFINITY, |coast| coast.inside),
        }
    }

    /// Whether a height at a place is clear of every hall, for a tunnel to one in the hall `home`:
    /// on the floor there, or as far under it or over it as leaves rock between the two. Into the
    /// floor of its own it may be cut.
    fn clear(&self, home: Option<usize>, (x, y, z): At) -> bool {
        self.halls.iter().enumerate().all(|(h, hall)| {
            let floors = hall.chambers.iter().filter(|chamber| chamber.holds((x, y))).map(|chamber| chamber.landing.z);
            let (low, high) = floors.fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), z| (low.min(z), high.max(z)));
            let low = if home == Some(h) { z } else { low };
            low > high || (low - 1.0..=high + 1.0).contains(&z) || z <= low - APART || z >= high + (HEADROOM + THICK) as f64
        })
    }

    /// What a tunnel to the room `c` may be at a place, over which is `column`: nothing so near
    /// one that is laid that no rock would be left between, but where their floors are one or it
    /// `joins` that.
    fn may(&self, c: usize, at: At, column: &Overhead, joins: Option<At>) -> May {
        let deep = column.land - at.2;
        let by_laid = || self.legs.get(&Self::plot(flat(at))).into_iter().flatten().filter(|leg| joins.is_none_or(|goal| !leg.contains(&goal))).any(|leg| {
            let (far, height) = beside_leg(flat(at), leg[0], leg[1]);
            let apart = (height - at.2).abs();
            far < BESIDE && apart > 1.0 && apart < (HEADROOM + THICK) as f64
        });
        if deep < -1.0 || !self.clear(self.rooms[c].hall, at) || by_laid() {
            return May::default();
        }
        let up = self.rooms[c].hall.is_none().then_some(self.rooms[c].chamber.landing.z);
        let level = deep <= 1.0;
        May {
            own: up.is_some_and(|z| column.first == z && column.land >= z - 1.0 && (z - at.2 <= 1.0 || column.line > ROAD)),
            rock: deep > APART && column.shore > ROAD,
            open: level || deep <= APART && column.line > ROAD,
            of: column.of.filter(|_| !level),
        }
    }

    /// How far a tunnel has got with one more place, none where it may not be there.
    fn on((phase, of): Got, may: May) -> Option<Got> {
        match may {
            May { own: true, .. } if phase == 0 => Some((0, of)),
            May { rock: true, .. } if phase <= 1 => Some((1, of)),
            May { open: true, .. } if of.is_none() || may.of.is_none() || of == may.of => Some((2, of.or(may.of))),
            _ => None,
        }
    }

    /// How far one has got at the end of a leg from `a` to `b`, neither of them a place of the
    /// lattice both.
    fn along(&self, c: usize, a: At, b: At, got: Got, joins: Option<At>) -> Option<Got> {
        paces(&[a, b]).into_iter().try_fold(got, |got, at| Self::on(got, self.may(c, at, &self.column(flat(at)), joins)))
    }

    /// The tunnel to the room `c` from what that is not joined to, in the fewest steps, and which
    /// that is; and none where there is none: the places of the lattice it might have run by, and
    /// how high.
    fn bored(&self, c: usize) -> Result<(Vec<At>, usize), HashSet<((i32, i32), i32)>> {
        let joined = |by: usize| self.with[by] == self.with[self.rooms[c].by];
        let known: Vec<(At, [f64; 2])> = self.known.iter().filter(|(_, _, by)| !joined(*by)).map(|&(at, about, _)| (at, about)).collect();
        let Point { x, y, z, .. } = self.rooms[c].chamber.landing;
        let end = (x, y, z);
        let at = |place: (i32, i32), k: i32| {
            let (x, y) = Self::place((x, y), place);
            (x, y, 1.0 + RISE * k as f64)
        };
        let steep = |a: At, b: At| (a.2 - b.2).abs() > (CLIMBS * (a.0 - b.0).span(a.1 - b.1)).max(RISE / 2.0);
        let mut columns: HashMap<(i32, i32), Overhead> = HashMap::new();
        let mut told: HashMap<(i32, i32, i32), May> = HashMap::new();
        let mut may = |(i, j, m): (i32, i32, i32)| *told.entry((i, j, m)).or_insert_with(|| {
            let (x, y) = Self::third((x, y), (i, j));
            let column = *columns.entry((i, j)).or_insert_with(|| self.column((x, y)));
            self.may(c, (x, y, 1.0 + RISE / 3.0 * m as f64), &column, None)
        });
        // The fewest steps there may be from a place to a goal, were it all rock.
        let mut left: HashMap<((i32, i32), i32), usize> = HashMap::new();
        let mut left = |place: (i32, i32), k: i32| *left.entry((place, k)).or_insert_with(|| {
            let (x, y, z) = at(place, k);
            let least = |&((gx, gy, gz), [wide, tall]): &(At, [f64; 2])| (((x - gx).span(y - gy) - wide - JOINS) / BORE).max(((z - gz).abs() - tall - CLIMBS * JOINS) / RISE);
            known.iter().map(least).fold(f64::INFINITY, f64::min).clamp(0.0, REACHED).ceil() as usize
        });
        // Every step, by the one it was taken from and how many there are to it, and those not
        // yet gone on from by the fewest a tunnel through each might have.
        let mut steps: Vec<(Step, usize, usize)> = Vec::new();
        let mut open: Vec<VecDeque<usize>> = Vec::new();
        let mut push = |steps: &mut Vec<(Step, usize, usize)>, open: &mut Vec<VecDeque<usize>>, step: Step, from: usize, gone: usize| {
            let most = gone + left(step.0, step.1);
            open.resize_with(open.len().max(most + 1), VecDeque::new);
            open[most].push_back(steps.len());
            steps.push((step, from, gone));
        };
        let mut taken: HashSet<Step> = HashSet::new();
        let first: Got = (u8::from(self.rooms[c].hall.is_some()), None);
        let first_k = ((z - 1.0) / RISE).round().max(0.0) as i32;
        push(&mut steps, &mut open, ((0, 0), first_k, DIRECTIONS.len(), first), usize::MAX, 0);
        while let Some(on) = open.iter_mut().find_map(VecDeque::pop_front) {
            let trail = || std::iter::successors(Some(on), |&at| Some(steps[at].1).filter(|&at| at != usize::MAX)).map(|at| steps[at].0);
            let (step, _, gone) = steps[on];
            let (place, k, way, got) = step;
            if !taken.insert(step) {
                continue;
            }
            let here = at(place, k);
            let back = || trail().map(|(place, k, ..)| if place == (0, 0) && k == first_k { end } else { at(place, k) });
            // Out on ground of another, or cut into it from its side and no one else's.
            let column = self.column(flat(here));
            let level = gone > 0 && (column.land - here.2).abs() <= 1.0 && column.shore > ROAD;
            let out = column.whose.filter(|(_, whose)| level && self.open(whose) && !joined(whose.tree) && (got.1.is_none() || got.1 == column.of));
            if let Some((_, whose)) = out.filter(|&(run, whose)| self.walked(flat(here), run, whose)) {
                return Ok((back().collect(), whose.tree));
            }
            let reached = |goal: &&Goal| {
                // Its last leg runs as clear of the rest as that does of another tunnel.
                let itself = || trail().skip(1).any(|(place, k, ..)| {
                    let was = at(place, k);
                    let (far, height) = beside_leg(flat(was), here, goal.at);
                    far < BESIDE && (height - was.2).abs() < (HEADROOM + THICK) as f64
                });
                got.1.is_none() && !steep(here, goal.at) && !itself() && self.along(c, here, goal.at, got, Some(goal.at)).is_some_and(|got| got.1.is_none())
            };
            let beside = square(Self::plot(flat(here))).filter_map(|plot| self.goals.get(&plot)).flatten();
            if let Some(goal) = beside.filter(|goal| !joined(goal.by) && (goal.at.0 - here.0).span(goal.at.1 - here.1) <= JOINS).find(reached) {
                let mut line: Vec<At> = std::iter::once(goal.at).chain(back()).collect();
                line.dedup_by(|a, b| (a.0 - b.0).span(a.1 - b.1) < 1e-6);
                return Ok((line, goal.by));
            }
            // On ahead first, so a tunnel runs straight where it may. A step off the middle of its
            // landing it turns as it will, or it could not go round that.
            let ways = if way < 6 { &[0, 1, 5][..] } else { &[0, 1, 2, 3, 4, 5] };
            let mut next_steps = Vec::new();
            for way in ways.iter().map(|turn| (way + turn) % 6) {
                let (da, db) = DIRECTIONS[way];
                let next = (place.0 + da, place.1 + db);
                let (x, y) = Self::place((x, y), next);
                if (x - end.0).span(y - end.1) > REACHED {
                    continue;
                }
                for up in [0, 1, -1] {
                    if k + up < 0 {
                        continue;
                    }
                    let got = (1..=3).try_fold(got, |got, s| Self::on(got, may((3 * place.0 + da * s, 3 * place.1 + db * s, 3 * k + up * s))));
                    let Some(got) = got else { continue };
                    let there = (next, k + up, if gone == 0 { DIRECTIONS.len() } else { way }, got);
                    // Over or under itself only with rock between.
                    let itself = || trail().any(|(place, before, ..)| place == next && RISE * ((k + up - before).abs() as f64) < APART);
                    if !taken.contains(&there) && !itself() {
                        next_steps.push(there);
                    }
                }
            }
            for step in next_steps {
                push(&mut steps, &mut open, step, on, gone + 1);
            }
        }
        Err(taken.into_iter().map(|(place, k, ..)| (place, k)).collect())
    }

    /// Whether ground is any to come out on: what is flown to leads back to none of its tree, so
    /// only once that is come to.
    fn open(&self, whose: &Whose) -> bool {
        !whose.flown || self.with[whose.tree] == 0
    }

    /// Whether one who is out on the ground of a run goes straight over that to its line, or to
    /// the middle of the landing it is: a higher one's ground may lie between.
    fn walked(&self, place: (f64, f64), run: u32, whose: Whose) -> bool {
        let at = strayed(place, self.seed);
        let run = &self.ground.runs[run as usize];
        let on_line = run.by(at.0, at.1);
        let turns = match whose.middle {
            Some(middle) => vec![at, (run.from.x, run.from.y), middle],
            None => vec![at, (on_line.x, on_line.y)],
        };
        let line: Vec<At> = turns.into_iter().map(|(x, y)| (x, y, run.from.z)).collect();
        paces(&line).into_iter().all(|(x, y, z)| (solid(&self.ground.by(x, y)) - z).abs() <= 1.0)
    }

    /// Takes a place for one a tunnel may lead to, and what it is by for worth looking at again.
    fn leads(&mut self, goal: Goal) {
        self.goals.entry(Self::plot(flat(goal.at))).or_default().push(goal);
        let k = ((goal.at.2 - 1.0) / RISE).round() as i32;
        let rooms = self.rooms;
        self.shut.retain(|&c, looked| {
            let Point { x, y, .. } = rooms[c].chamber.landing;
            Self::near((x, y), flat(goal.at), JOINS).all(|place| (k - 2..=k + 2).all(|k| !looked.contains(&(place, k))))
        });
    }

    /// Bores until all of so many `trees` and every room are joined.
    ///
    /// Each tree and each chamber has a turn, the highest first as the lines are laid, or its rock
    /// would be bored through by the rest before it has a way of its own: from whichever landing
    /// of all it is joined to lies nearest, to whatever those are not joined to yet, whether that
    /// is come to or not. As each turn makes one of two, after the last all are one.
    fn through(mut self, trees: usize) -> Vec<Vec<At>> {
        let count = trees + self.rooms.iter().filter(|room| room.hall.is_some()).count();
        self.with = (0..count).collect();
        for room in self.rooms.iter().filter(|room| room.hall.is_some()) {
            let Chamber { landing: Point { x, y, z, .. }, wide, .. } = room.chamber;
            self.known.push(((x, y, z), [wide, 0.0], room.by));
            for (x, y) in Self::near((x, y), (x, y), wide - 2.0 * FRAYED).map(|at| Self::place((x, y), at)) {
                self.leads(Goal { at: (x, y, z), by: room.by });
            }
        }
        // Where there is open ground of each tree, and between what heights, a few plots at a time.
        const ABOUT: f64 = 2.0 * PLOT;
        let mut parts: BTreeMap<(i32, i32, usize, bool), [f64; 2]> = BTreeMap::new();
        for &(i, j) in self.ground.plots.keys() {
            let column = self.column(((i as f64 + 0.5) * PLOT, (j as f64 + 0.5) * PLOT));
            if let Some((_, Whose { tree, flown, .. })) = column.whose {
                let [low, high] = parts.entry((i.div_euclid(2), j.div_euclid(2), tree, flown)).or_insert([f64::INFINITY, f64::NEG_INFINITY]);
                (*low, *high) = (low.min(column.land), high.max(column.land));
            }
        }
        let mut grounds: Vec<((At, [f64; 2], usize), bool)> = parts.into_iter().map(|((i, j, tree, flown), [low, high])| {
            let at = ((i as f64 + 0.5) * ABOUT, (j as f64 + 0.5) * ABOUT, (low + high) / 2.0);
            ((at, [ABOUT, (high - low) / 2.0 + 1.0], tree), flown)
        }).collect();
        let mut turns = vec![0; count];
        loop {
            let (known, rest) = std::mem::take(&mut grounds).into_iter().partition::<Vec<_>, _>(|&((.., tree), flown)| !flown || self.with[tree] == 0);
            grounds = rest;
            // Any that was not found a way before may be let out by ground there is now.
            if known.iter().any(|(_, flown)| *flown) {
                self.shut.clear();
            }
            self.known.extend(known.into_iter().map(|(known, _)| known));
            // How far each has to go to what it is not joined to, and those with any in reach.
            let far = |c: usize| {
                let Room { chamber: Chamber { landing: end, .. }, by, .. } = &self.rooms[c];
                let others = self.known.iter().filter(|(_, _, other)| self.with[*other] != self.with[*by]);
                let near = others.map(|(at, [wide, tall], _)| ((at.0 - end.x).span(at.1 - end.y) - wide, ((at.2 - end.z).abs() - tall) / CLIMBS));
                near.filter(|(off, _)| *off <= REACHED).map(|(off, up)| off.max(up)).fold(f64::INFINITY, f64::min)
            };
            let free = (0..self.rooms.len()).filter(|c| self.with[self.rooms[*c].by] != 0 && !self.shut.contains_key(c));
            let free: Vec<(f64, usize)> = free.map(|c| (far(c), c)).filter(|(far, _)| far.is_finite()).collect();
            let (joined, rooms) = (&self.with, self.rooms);
            let with = |by: usize| free.iter().filter(move |(_, c)| joined[rooms[*c].by] == joined[by]);
            let high = |by: usize| self.rooms.iter().filter(|room| room.by == by).map(|room| room.chamber.landing.z).fold(f64::NEG_INFINITY, f64::max);
            let next = (0..count).filter(|&by| with(by).next().is_some()).min_by(|&a, &b| turns[a].cmp(&turns[b]).then(high(b).total_cmp(&high(a))));
            let Some((by, c)) = next.and_then(|by| Some((by, with(by).min_by(|a, b| a.0.total_cmp(&b.0))?.1))) else { break };
            let (way, to) = match self.bored(c) {
                Ok(way) => way,
                Err(looked) => {
                    self.shut.insert(c, looked);
                    continue;
                }
            };
            turns[by] += 1;
            for &at in way.iter().take(way.len() - 1).skip(1) {
                self.known.push((at, [0.0; 2], by));
                self.leads(Goal { at, by });
            }
            // It comes to every chamber whose floor it runs on, and to all of that.
            let runs = |chamber: &Chamber| way.iter().any(|at| chamber.within(flat(*at)) >= 0.0 && (at.2 - chamber.landing.z).abs() <= 1.0);
            let on = self.rooms.iter().filter(|room| room.hall.is_some() && runs(&room.chamber)).map(|room| room.by);
            let one: Vec<usize> = on.chain([by, to]).map(|by| self.with[by]).collect();
            let first = one.iter().copied().fold(by, usize::min);
            self.with.iter_mut().filter(|with| one.contains(with)).for_each(|with| *with = first);
            for leg in way.windows(2) {
                let beside = paces(leg).into_iter().flat_map(|(x, y, _)| square(Self::plot((x, y))));
                for plot in beside.collect::<BTreeSet<(i32, i32)>>() {
                    self.legs.entry(plot).or_default().push([leg[0], leg[1]]);
                }
            }
            self.laid.push(way);
        }
        self.laid
    }
}

/// Where a place lies in the plan the ground is read by: the outline of every
/// plateau strays in it, and the ground is read whole at the place strayed to.
fn strayed((x, y): (f64, f64), seed: u64) -> (f64, f64) {
    let stray = |k: u64| STRAY * simplex_2d(x / WANDERS, y / WANDERS, seed ^ k);
    (x + stray(noise::STRAY[0]), y + stray(noise::STRAY[1]))
}

/// The point `p` where it lies in that plan.
fn placed(p: &Point, seed: u64) -> Point {
    let (x, y) = strayed((p.x, p.y), seed);
    Point { x, y, ..*p }
}

/// The place that lies at `at` in that plan: it strays less than it goes, so
/// stepping back by what is left over comes to it.
fn unstrayed(at: (f64, f64), seed: u64) -> (f64, f64) {
    (0..40).fold(at, |place, _| {
        let (x, y) = strayed(place, seed);
        (place.0 + 0.7 * (at.0 - x), place.1 + 0.7 * (at.1 - y))
    })
}

/// How far a place lies off the leg from `a` to `b`, and how far along
/// the leg, none to whole, the nearest place of it lies.
fn off_leg(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let along = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy).max(1e-12)).clamp(0.0, 1.0);
    ((p.0 - a.0 - along * dx).span(p.1 - a.1 - along * dy), along)
}

/// How far inside a `shore` a place lies, in tiles, and less than nought off it, and the
/// way inward from the nearest of the shore.
pub(crate) fn shored(shore: &[(f64, f64)], (x, y): (f64, f64)) -> (f64, (f64, f64)) {
    let (mut within, mut near, mut off) = (false, f64::INFINITY, (0.0, 0.0));
    for (k, a) in shore.iter().enumerate() {
        let b = shore[(k + 1) % shore.len()];
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let along = (((x - a.0) * dx + (y - a.1) * dy) / (dx * dx + dy * dy).max(1e-9)).clamp(0.0, 1.0);
        let (ox, oy) = (x - a.0 - dx * along, y - a.1 - dy * along);
        if ox * ox + oy * oy < near {
            (near, off) = (ox * ox + oy * oy, (ox, oy));
        }
        within ^= (a.1 > y) != (b.1 > y) && x < a.0 + (y - a.1) * dx / dy;
    }
    let far = if within { near.sqrt() } else { -near.sqrt() };
    let out = if far.abs() > 1e-9 { far } else { f64::INFINITY };
    (far, (off.0 / out, off.1 / out))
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

/// The places along a way it is judged at, no more than a tile apart.
fn paces(way: &[At]) -> Vec<At> {
    way.windows(2).flat_map(|leg| {
        let ((ax, ay, az), (bx, by, bz)) = (leg[0], leg[1]);
        let count = (bx - ax).span(by - ay).ceil().max(1.0) as usize;
        (0..=count).map(move |k| k as f64 / count as f64).map(move |on| (ax + (bx - ax) * on, ay + (by - ay) * on, az + (bz - az) * on))
    }).collect()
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

    /// Every land tile reached from the ground at `from` at no more than
    /// `up` levels up a step and any drop down, or by any of `throws`, over the tiles `at` gives, each its place and its
    /// level: a column's ground, and the floors of the ways under it,
    /// each stepped to from under the rock over it.
    fn walked(at: impl Fn(i32, i32) -> Column, from: (i32, i32), up: i32, throws: &[Bouncer]) -> HashSet<(i32, i32, i32)> {
        // Each column is stepped into from six sides and read once.
        let mut columns = HashMap::new();
        let start = (from.0, from.1, at(from.0, from.1).top.level);
        let mut seen = HashSet::from([start]);
        let mut queue = VecDeque::from([start]);
        while let Some((q, r, here)) = queue.pop_front() {
            for bouncer in throws.iter().filter(|bouncer| bouncer.tile == (q, r) && bouncer.level == here) {
                let lands = (bouncer.onto.0, bouncer.onto.1, here + bouncer.levels as i32 - OVERSHOT);
                if seen.insert(lands) {
                    queue.push_back(lands);
                }
            }
            for d in DIRECTIONS {
                let (q, r) = (q + d.0, r + d.1);
                let tiles = columns.entry((q, r)).or_insert_with(|| at(q, r).tiles().filter(|floor| !floor.spot.sea()).map(|floor| (floor.spot.level, floor.roof)).collect::<Vec<_>>());
                for &mut (level, roof) in tiles {
                    if level - here <= up && here < roof && seen.insert((q, r, level)) {
                        queue.push_back((q, r, level));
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

    /// Where a way comes down to the shore, a jump over a swimmer.
    fn ashore(island: &Island) -> (i32, i32) {
        let &(x, y, _) = island.ways.last().and_then(|way| way.last()).expect("a way");
        let (eq, er) = island.cloud.tile_at(x, y);
        let mut near = super::near((eq, er), 8);
        let swum = |&(q, r): &(i32, i32)| !island.at(q, r).top.sea() && island.at(q, r).top.level <= JUMP as i32 && DIRECTIONS.iter().any(|(dq, dr)| island.at(q + dq, r + dr).top.sea());
        near.find(swum).unwrap_or_else(|| panic!("no way out of the sea on the island at {:?}", island.centre))
    }

    /// Every point of an island is somewhere: on ground of its own at its height, in the
    /// rock, or on another's ground near its height, but for the few nothing comes to
    /// ([`Island::lost`]). And none of those is out of reach: each that has ground or a room
    /// of its own is come to from the sea, on foot, by a throw or by a glide.
    #[test]
    fn every_point_is_somewhere_and_none_is_out_of_reach() {
        for island in islands() {
            let landings = || island.halls.iter().flat_map(Hall::landings);
            assert_eq!(island.points().len() + landings().count() + island.left.len(), island.cloud.points.len(), "a point is nowhere on the island at {:?}", island.centre);
            let come = walked(|q, r| island.at(q, r), ashore(&island), JUMP as i32, &island.bouncers);
            let comes = |p: &Point| near(island.cloud.tile_at(p.x, p.y), 2).any(|(q, r)| island.at(q, r).tiles().any(|floor| (f64::from(floor.spot.level) - p.z).abs() <= ITS && come.contains(&(q, r, floor.spot.level))));
            // A flight leaves from the brow over where its line meets the land.
            let leaves = |(x, y, z): At| near(island.cloud.tile_at(x, y), 2).any(|(q, r)| f64::from(island.at(q, r).top.level) >= z - ITS && come.contains(&(q, r, island.at(q, r).top.level)));
            for (i, p) in island.points().iter().enumerate() {
                let (q, r) = island.cloud.tile_at(p.x, p.y);
                let stands = island.at(q, r).top;
                // Its ground, or the river that runs over it in a bed.
                assert!((stands.surface - p.z).abs().min(stands.water.map_or(f64::INFINITY, |water| (water.1 - p.z).abs())) < 1.0, "the {:?} at ({:.0}, {:.0}, {:.1}) on the island at {:?} stands at {:.1}", p.kind, p.x, p.y, p.z, island.centre, stands.surface);
                assert!(comes(p) || island.flights.iter().any(|&(k, from)| k == i && leaves(from)), "nothing comes to the {:?} at ({:.0}, {:.0}, {:.0}) on the island at {:?}", p.kind, p.x, p.y, p.z, island.centre);
            }
            for p in landings() {
                assert!(comes(&p), "nothing comes to the room at ({:.0}, {:.0}, {:.0}) on the island at {:?}", p.x, p.y, p.z, island.centre);
            }
        }
    }

    /// The rock over a hall is whole: none by its air is thinner than three tiles about a
    /// corner but a slab, and none hangs from it as a post.
    #[test]
    fn the_rock_over_a_hall_is_whole() {
        for island in islands() {
            for chamber in island.halls.iter().flat_map(|hall| &hall.chambers) {
                for (q, r) in near(island.cloud.tile_at(chamber.landing.x, chamber.landing.y), chamber.wide as i32) {
                    let column = island.at(q, r);
                    let Some(k) = column.under.iter().position(|floor| !floor.spot.road && floor.bored) else { continue };
                    let over = if k == 0 { column.top.level } else { column.under[k - 1].spot.level };
                    let roof = column.under[k].roof;
                    assert!(roof + THICK <= over + 1, "the rock over ({q}, {r}) is thin");
                    let round = DIRECTIONS.map(|(dq, dr)| island.at(q + dq, r + dr).rock(roof + 1));
                    assert!(roof + THICK >= over || (0..6).any(|k| round[k] && round[(k + 1) % 6]), "a post hangs at ({q}, {r}) from {over} to {roof}");
                }
            }
        }
    }

    /// Thin rock is a window where a headroom of it lies between the foot and
    /// the slab that is to stay, on the rock under it, and no window where there
    /// is less.
    #[test]
    fn a_window_has_a_headroom_and_a_sill() {
        let thin = |runs: &'static [(i32, i32)]| move |z: i32| runs.iter().any(|&(from, to)| (from..=to).contains(&z));
        let opened = |foot: i32, most: i32, runs| Island::windows(foot, most, thin(runs)).iter().map(|window| (window.spot.level, window.roof)).collect::<Vec<_>>();
        assert_eq!(opened(0, 40, &[(5, 10), (14, 18), (20, 60)]), [(4, 10), (19, 40)]);
        assert_eq!(opened(3, 40, &[(0, 9)]), [(3, 9)]);
        assert_eq!(opened(3, 8, &[(0, 60)]), []);
    }

    /// Some halls are shut in the rock but for the ways into them, and some are
    /// open at a side, to the ground beside them or out over it.
    #[test]
    fn a_hall_is_shut_or_open_as_it_was_drawn() {
        let mut wide = Vec::new();
        for island in islands() {
            for hall in &island.halls {
                let tiles: HashSet<(i32, i32)> = hall.chambers.iter().flat_map(|chamber| near(island.cloud.tile_at(chamber.landing.x, chamber.landing.y), chamber.wide as i32 + 3)).collect();
                let floor = |(q, r): (i32, i32)| island.dry(q, r).under.iter().find(|floor| floor.bored).copied();
                let opens = |&tile: &(i32, i32)| {
                    let Some(floor) = floor(tile).filter(|floor| !floor.spot.road) else { return false };
                    DIRECTIONS.iter().map(|d| island.dry(tile.0 + d.0, tile.1 + d.1)).any(|beside| beside.under.is_empty() && beside.top.level + 1 < floor.roof)
                };
                wide.push(tiles.iter().filter(|tile| opens(tile)).count());
            }
        }
        let (shut, open) = (wide.iter().filter(|&&tiles| tiles == 0).count(), wide.iter().filter(|&&tiles| tiles > 8).count());
        assert!(shut > 0 && open > 0, "{shut} halls shut and {open} open of {}: {wide:?}", wide.len());
    }

    /// Stone stands on the floors of the halls and hangs over them, and nowhere
    /// else under the ground: none on a way, none that stands on a landing's
    /// middle, and what hangs has air under it. Most tiles have none.
    #[test]
    fn stone_grows_in_the_halls_alone() {
        let (mut stands, mut hangs, mut bare) = (0, 0, 0);
        let mut pillars = HashSet::new();
        for island in islands() {
            for hall in &island.halls {
                for chamber in &hall.chambers {
                    let middle = island.cloud.tile_at(chamber.landing.x, chamber.landing.y);
                    for (q, r) in near(middle, chamber.wide as i32 + 6) {
                        for floor in &island.at(q, r).under {
                            let cover = island.cover_under(q, r, floor);
                            let slots = |of: Content| (0..TILE_SLOTS as usize).filter(|&k| cover.content(k) == of).count();
                            let (up, down, whole) = (slots(Content::Stalagmite), slots(Content::Stalactite), slots(Content::Pillar));
                            assert!(cover.is_empty() || floor.bored && !floor.spot.road, "stone at ({q}, {r}) in no hall");
                            assert!(down == 0 || floor.roof - floor.spot.level >= AIRY, "a stalactite hangs low at ({q}, {r})");
                            assert!(whole == 0 || whole == 1 && up + down == 0 && (SPANNED[0]..=SPANNED[1]).contains(&(floor.roof - floor.spot.level)), "{whole} pillars at ({q}, {r})");
                            if whole == 1 {
                                pillars.insert((q, r));
                            }
                            let level = floor.spot.level;
                            let over = |d: &(i32, i32)| island.dry(q + d.0, r + d.1).tiles().any(|there| (level - APART as i32..level - 1).contains(&there.spot.level) && there.roof > level + 1);
                            assert!(up + whole == 0 || !DIRECTIONS.iter().any(over), "stone on the edge at ({q}, {r}, {level})");
                            let steps = DIRECTIONS.map(|(dq, dr)| !island.dry(q + dq, r + dr).rock(floor.roof + ROOTED));
                            assert!((1..=6).all(|k| !steps[k - 1] || cover.content(k) != Content::Stalactite) && (whole == 0 && cover.content(0) != Content::Stalactite || !steps.contains(&true)), "a root comes out of the rock at ({q}, {r}, {})", floor.roof);
                            assert!(up + whole == 0 || (q, r) != middle || (floor.spot.surface - chamber.landing.z).abs() > 1.0, "a stalagmite on the landing at ({q}, {r})");
                            stands += up;
                            hangs += down;
                            bare += usize::from(cover.is_empty());
                        }
                    }
                }
            }
        }
        let alone = |&&at: &&(i32, i32)| pillars.iter().all(|&other| other == at || apart(at, other) > LONE);
        assert!(!pillars.is_empty() && pillars.iter().all(|at| alone(&at)), "of {} pillars some stand together", pillars.len());
        assert!(0 < stands && 0 < hangs && stands + hangs < bare, "{stands} stand and {hangs} hang, and {bare} tiles have none");
    }

    /// No bouncer throws higher than the cloud says, however low that is, and one in a hall
    /// stands on its floor, clear of stone, and throws up to that under the roof.
    #[test]
    fn a_bouncer_throws_as_high_as_it_may_and_under_its_roof() {
        let lower = islands().map(|island| Island::solve(Cloud { bounds: throw::Bounds { high: 15, far: 50 }, ..island.cloud }));
        for island in islands().chain(lower) {
            assert!(island.bouncers.iter().all(|bouncer| bouncer.levels <= island.cloud.bounds.high));
            for bouncer in island.bouncers.iter().filter(|bouncer| island.at(bouncer.tile.0, bouncer.tile.1).top.level != bouncer.level) {
                let floor = |(q, r): (i32, i32), level: i32| island.at(q, r).under.into_iter().find(|floor| floor.bored && floor.spot.level == level).unwrap_or_else(|| panic!("no floor at ({q}, {r}, {level}) for {bouncer:?}"));
                let (q, r) = bouncer.tile;
                assert_eq!(island.cover_under(q, r, &floor((q, r), bouncer.level)), Cover::NONE.with_bouncer(bouncer.levels));
                assert!(floor((q, r), bouncer.level).roof - bouncer.level >= bouncer.levels as i32 + HEADROOM, "{bouncer:?} throws one into the roof");
                assert!(near((q, r), 1).filter(|&side| side != (q, r)).all(|(q, r)| island.cover_under(q, r, &floor((q, r), bouncer.level)).is_empty()), "stone stands by {bouncer:?}");
                floor(bouncer.onto, bouncer.level + bouncer.levels as i32 - OVERSHOT);
            }
        }
    }

    /// What is flown to is glided to from a brow that is come to, no steeper than a glider sinks
    /// and clear of every tile until it is over the point's own plateau.
    #[test]
    fn what_is_flown_to_is_glided_to() {
        // One has what is flown to as the world is.
        let flown = Island::of(&HexLattice::new(ISLAND_CELL), (2, -4), crate::WORLD_SEED);
        for island in islands().chain(flown) {
            let level = |x: f64, y: f64| {
                let (q, r) = island.cloud.tile_at(x, y);
                let level = island.at(q, r).top.level;
                (q, r, level)
            };
            let come = walked(|q, r| island.at(q, r), ashore(&island), JUMP as i32, &island.bouncers);
            for (p, (x, y, z)) in island.flights.iter().map(|&(i, from)| (&island.points()[i], from)) {
                let far = (x - p.x).span(y - p.y);
                let on = |out: f64| level(p.x + (x - p.x) * out / far, p.y + (y - p.y) * out / far);
                let brow = (0..=2 * WIDEST as i32).map(|k| on(far + k as f64)).find(|at| at.2 as f64 >= z - ITS && come.contains(at));
                assert!(brow.is_some(), "no one stands where the flight to ({:.0}, {:.0}) on the island at {:?} leaves from", p.x, p.y, island.centre);
                let top = p.z - WALL / 2.0;
                let over = (0..2 * far as i32).map(|k| far - k as f64 / 2.0).find(|&out| {
                    let ground = on(out).2 as f64;
                    let high = z - FLIGHT * (far - out);
                    assert!(ground <= high || out > far - WIDEST, "the flight to ({:.0}, {:.0}) on the island at {:?} meets the ground {out:.0} off it", p.x, p.y, island.centre);
                    ground >= top && out < gap(p)
                });
                assert!(over.is_some(), "the flight to ({:.0}, {:.0}) on the island at {:?} comes down short", p.x, p.y, island.centre);
            }
        }
    }

    /// Whoever stands anywhere on an island gets off it to the sea, by steps down
    /// and no more than a jump up, and every piece of rock goes on to what stands. So
    /// no ground is made that nothing joins, and none hangs in the air. On the last
    /// two a cavern's hill and a landing's flat stand among higher points.
    #[test]
    fn no_ground_is_shut_in_and_no_rock_hangs() {
        let crowded = [(14, 9), (11, 10)].into_iter().filter_map(|cell| Island::of(&HexLattice::new(ISLAND_CELL), cell, crate::WORLD_SEED));
        for island in islands().chain(crowded) {
            let columns: HashMap<(i32, i32), Column> = near(island.centre, REACH).map(|(q, r)| ((q, r), island.at(q, r))).collect();
            let tiles: HashMap<(i32, i32), Vec<(i32, i32)>> = columns.iter().map(|(&at, column)| (at, column.tiles().map(|floor| (footing(&floor.spot), floor.roof)).collect())).collect();
            let mut out: HashSet<Place> = columns.iter().filter(|(_, column)| column.top.sea()).map(|(&(q, r), _)| (q, r, 0)).collect();
            let mut queue: Vec<Place> = out.iter().copied().collect();
            let beside = |(q, r, _): Place| DIRECTIONS.map(|(dq, dr)| (q + dq, r + dr)).into_iter().flat_map(|at| tiles.get(&at).into_iter().flatten().enumerate().map(move |(k, &floor)| ((at.0, at.1, k), floor)));
            while let Some(here) = queue.pop() {
                let (to, over) = tiles[&(here.0, here.1)][here.2];
                for (side, (from, roof)) in beside(here) {
                    if to - from <= JUMP as i32 && to.max(from) < over.min(roof) && out.insert(side) {
                        queue.push(side);
                    }
                }
            }
            let shut: Vec<Place> = tiles.iter().flat_map(|(&(q, r), floors)| (0..floors.len()).map(move |k| (q, r, k))).filter(|place| !out.contains(place)).collect();
assert!(shut.is_empty(), "{} tiles are shut in on the island at {:?}: {:?}", shut.len(), island.centre, &shut[..shut.len().min(10)]);
            // Each column's runs of rock, from the first level to the last, the
            // lowest first.
            let runs: HashMap<(i32, i32), Vec<(i32, i32)>> = columns.iter().map(|(&at, column)| {
                let run = |k: usize, floor: Floor| (column.under.get(k).map_or(i32::MIN, |under| under.roof + 1), floor.spot.level);
                (at, column.tiles().enumerate().map(|(k, floor)| run(k, floor)).collect::<Vec<_>>().into_iter().rev().collect())
            }).collect();
            let mut stands: HashSet<Place> = runs.keys().map(|&(q, r)| (q, r, 0)).collect();
            let mut queue: Vec<Place> = stands.iter().copied().collect();
            while let Some((q, r, k)) = queue.pop() {
                let (low, high) = runs[&(q, r)][k];
                for (side, runs) in DIRECTIONS.iter().map(|d| (q + d.0, r + d.1)).filter_map(|side| Some((side, runs.get(&side)?))) {
                    for (j, _) in runs.iter().enumerate().filter(|(_, run)| run.0 <= high && run.1 >= low) {
                        if stands.insert((side.0, side.1, j)) {
                            queue.push((side.0, side.1, j));
                        }
                    }
                }
            }
            let hangs = runs.iter().flat_map(|(&(q, r), runs)| (0..runs.len()).map(move |k| (q, r, k))).find(|run| !stands.contains(run));
            assert!(hangs.is_none(), "rock hangs in the air at {hangs:?} on the island at {:?}", island.centre);
        }
    }

    /// Whoever stands on a flat gets back to its point, near it and at no
    /// more than a jump a step, however ways run over it: a piece one cut
    /// off under it would be a hole.
    #[test]
    fn no_way_cuts_a_hole_in_a_flat() {
        for island in islands() {
            for p in island.points() {
                let start = island.cloud.tile_at(p.x, p.y);
                let near = |q: i32, r: i32, most: f64| {
                    let (x, y) = island.local(q, r);
                    (x - p.x).span(y - p.y) <= most
                };
                let wide = p.wide * EDGE[1];
                // From the point back, to whatever steps to what is come to.
                let mut back = HashSet::from([(start.0, start.1, island.dry(start.0, start.1).top.level)]);
                let mut queue = VecDeque::from_iter(back.iter().copied());
                while let Some((q, r, to)) = queue.pop_front() {
                    for (q, r) in DIRECTIONS.map(|(dq, dr)| (q + dq, r + dr)).into_iter().filter(|&(q, r)| near(q, r, 2.0 * wide)) {
                        for level in island.dry(q, r).tiles().map(|floor| floor.spot.level) {
                            if to - level <= JUMP as i32 && back.insert((q, r, level)) {
                                queue.push_back((q, r, level));
                            }
                        }
                    }
                }
                let reach = wide as i32 + 1;
                for (q, r) in (-reach..=reach).flat_map(|dq| (-reach..=reach).map(move |dr| (start.0 + dq, start.1 + dr))).filter(|&(q, r)| near(q, r, wide)) {
                    let top = island.dry(q, r).top;
                    let flat = !top.road && island.flat(&island.open, island.local(q, r)) == Some(p.z);
                    assert!(!flat || back.contains(&(q, r, top.level)), "no way back from ({q}, {r}) at {} to the {:?} at {start:?}", top.level, p.kind);
                }
            }
        }
    }

    /// Ways run under the land: the islands hold tiles with a floor
    /// beneath them, each with its headroom or more of air over it, or
    /// over whoever swims there, and rock over that under the ground, and
    /// where a way comes out from under, its floor is the ground. On the
    /// last island ways come out through brows, level with their tops.
    #[test]
    fn a_way_under_the_land_keeps_its_roof() {
        let (mut hollow, mut mouths) = (0, 0);
        let brows = Island::of(&HexLattice::new(ISLAND_CELL), (11, 10), crate::WORLD_SEED);
        for island in islands().chain(brows) {
            let legs = island.burrows.values().flatten().flat_map(|&[a, b]| {
                let far = (b.x - a.x).span(b.y - a.y).ceil().max(1.0);
                (0..=far as i32).map(move |k| k as f64 / far).map(move |t| (a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t))
            });
            let along: HashSet<(i32, i32)> = legs.map(|(x, y)| island.cloud.tile_at(x, y)).collect();
            for (q, r) in along.iter().flat_map(|&tile| near(tile, 3)).collect::<HashSet<_>>() {
                let here = island.at(q, r);
                let mut over = here.top.level;
                for &Floor { spot, roof, .. } in &here.under {
                    hollow += 1;
                    assert!(roof - footing(&spot) >= HEADROOM && roof < over, "a floor at {} under rock from {roof} to {over} at ({q}, {r})", spot.level);
                    over = spot.level;
                    mouths += DIRECTIONS.iter().map(|d| island.at(q + d.0, r + d.1)).filter(|out| out.under.is_empty() && out.top.road && (out.top.surface - spot.surface).abs() <= 1.0).count();
                }
            }
        }
        assert!(hollow > 0 && mouths > 0, "{hollow} tiles over a way and {mouths} of them at its mouth");
    }

    /// Under a brow as in the open, every plateau whose slab comes out over a
    /// place has its rock drawn there, one that stands lower than another too, and
    /// some lie open under a higher slab.
    #[test]
    fn every_slab_over_a_place_is_there() {
        let (mut under, mut twice) = (0, 0);
        for island in islands().take(4) {
            for (q, r) in near(island.centre, ISLAND_CELL as i32).step_by(3) {
                let place = island.local(q, r);
                let by = island.by(&island.open, place);
                let jut = island.jut(place, &by);
                let tunnels = !Island::beside(&island.burrows, place, ROAD).is_empty();
                if tunnels || jut <= 0.0 || island.flat(&island.open, place).is_some() || island.halls.iter().any(|hall| hall.over(place).is_some()) {
                    continue;
                }
                let column = island.drawn(q, r);
                let treads = island.treads(place, island.roll(place)).by_line(&by);
                let nothing = High { stands: f64::NEG_INFINITY, plain: f64::NEG_INFINITY };
                for brow in by.iter().filter(|_| !column.top.sea()) {
                    let slab = stood(brow, &by, nothing, jut, |height| treads.high(height), |brow, foot| treads.share(brow, foot, jut));
                    let level = Spot::land(slab.stands).level;
                    assert!(column.rock(level), "no rock at {level} of the slab over ({q}, {r}) on the island at {:?}: {column:?}", island.centre);
                    under += i32::from(level < column.top.level && !column.under.is_empty());
                }
                twice += i32::from(column.under.iter().filter(|floor| !floor.bored).count() > 1);
            }
        }
        assert!(under > 100 && twice > 10, "{under} slabs under a brow, and {twice} places with one open under another");
    }

    /// The land of some points is wooded and of more is open, a spring's
    /// always. What grows stands on open ground over the
    /// sand, clear of ways, water and flats; and trees stand thicker where
    /// a wood does than in the open, where some do too.
    #[test]
    fn a_wood_stands_clear_of_ways_water_and_flats() {
        let (mut wooded, mut open) = (0, 0);
        let (mut trees, mut tiles) = ([0; 2], [0; 2]);
        for island in islands() {
            for p in island.points() {
                assert!(p.wood == 0.0 || p.kind != Kind::Spring, "a spring is wooded");
                *if p.wood > 0.0 { &mut wooded } else { &mut open } += 1;
            }
            let woods = island.wooded();
            for q in (-300..300).step_by(3) {
                for r in (-300..300).step_by(3) {
                    let (q, r) = (island.centre.0 + q, island.centre.1 + r);
                    let top = island.at(q, r).top;
                    let bare = top.road || top.water.is_some() || top.level < SOIL || island.flat(&island.open, island.local(q, r)).is_some();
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
        let stands = |i: &usize| !island.risen.contains(i) && island.flights.iter().all(|flight| flight.0 != *i);
        let low = (0..island.points().len()).filter(stands).map(|i| &island.points()[i]).min_by(|a, b| a.z.total_cmp(&b.z)).expect("a point");
        let (q, r) = island.cloud.tile_at(low.x, low.y);
        // By the sea as well: a beach may end at a cliff either way.
        let left = spread(vec![(q, r, 0)], &|here, from| {
            let (to, at) = (footing(&here.spot), footing(&from.spot));
            to - at <= JUMP as i32 && here.roof.min(from.roof).saturating_sub(to.max(at)) >= HEADROOM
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
