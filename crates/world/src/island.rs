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
//! ([`Kind`]), a peak, a landing, a crag or a spring,
//! every one of them drawn from the world's seed and the island's cell
//! with no regard to any other. Nothing in the cloud is arranged, and what
//! its odds are drawn to is [`crate::compose`]'s; making
//! ground of it is the solver's work ([`Island::solve`]), and the same
//! cloud solves to the same ground. Caverns are drawn beside the points, each
//! with chambers of its own.
//!
//! **The tree.** The solver joins the points into one tree, and the tree is what
//! the ground is made of: every place belongs to the stretch of it that lies
//! nearest and stands at the height that has there. So from anywhere the ground
//! lies level all the way to a line that is walked, and none is made that nothing
//! joins. A line climbs by a few **terraces** ([`PLATFORM`]) with a slope between
//! each two ([`Slope`]), a slope to walk where the line passes and closing into a
//! cliff either side ([`FAN`]). Nothing marks a line but that, and that it is kept
//! clear.
//!
//! A line is straight where its ends stand far enough apart for their heights
//! ([`CLIMBS`]), or goes round the higher of them, or in legs across the line
//! between them. The joins that ask the least are laid first, each from a point
//! already on the tree or from anywhere along a line. No two lines cross, whatever
//! their heights, nor lie nearer each other than their slopes have the room for
//! ([`ASIDE`]): the ground of one would cut the other's. A line may wall off a
//! point none comes to yet: the tree is grown again from that point, and the one
//! that joins the most stands, the most brows of hills first. A point no line has the
//! room to come to is come to by throws ([`Island::risen`]), or
//! makes no ground ([`Island::left`]): it would be a pit. No line goes on
//! from a point a lake lies over. From the tree one more line comes down to the
//! shore, so all that is joined is walked to from the sea.
//!
//! **Ground.** Ground of one height about a line or a point is a **plateau**, its
//! outline straying in the plan ([`strayed`]). Two plateaus meet at a **face**, a
//! straight band about the line midway between their nearest places ([`BAND`]). A
//! plateau stands at its
//! height and down its face toward every lower one, and the ground at a
//! place is the highest standing there: plateaus of one height are one,
//! and an island is blocks of ground, each with an outline of its own,
//! never a hill cut in rings. Only the sea's bed slopes, each stretch of
//! it down a run from the shore to the floor off it.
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
//! as far as it is wide, its edge wandering, or to where another point is
//! nearer, and is one piece. A landing's is bare, for whatever comes to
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
//! as steeply as a glider sinks at the most ([`FLIGHT`]).
//!
//! **Caverns.** A cavern is a few chambers in the rock ([`Cavern`]), each with a
//! landing at its middle and a height, a width and a roof of its own. Over it, or
//! over a few that lie together ([`Cavern::hilled`]), is a
//! point of the open ground like any other, its brow, as high as its roofs ask or
//! as the land about it stands, and from there the hill runs out level over every
//! chamber and round it ([`Cavern::held`]). So there is rock over every one,
//! wherever it was drawn, and one is shut in its hill but for its mouths
//! or open at a side as its chambers and what lies by them were drawn. Chambers
//! that meet are one hall ([`Hall`]), with a wall between two where one stands
//! higher, and those drawn nearly on one another are one larger room with one
//! floor. A hall's floor is ground
//! about its landings and the tunnels that come to them, by the open ground's
//! own rules, with the rock about it for a shore. It is hollow only as far as
//! the land over it lets it be: where that falls away the hall is open at its
//! side.
//!
//! A hall is joined to the rest by its **mouths** ([`mouths`]): points of the open
//! ground at the foot of its hill, as high as a landing in it, that the tree comes
//! to like any other. A **tunnel** goes in at each, straight to that landing, and on
//! from there to the others, in legs or wound inside the rock where they stand
//! higher or lower ([`tunnels`]). Its tiles are tiles of their own in their columns,
//! beneath the ones above, with their headroom and an arch of rock over them. It is
//! bored through the finished land and comes out of it nowhere but at a mouth, so no
//! rule is needed for one that runs over the ground. Where no line has the room to come
//! to a mouth and the land lies over it, the tunnel runs on to where it comes out of
//! that ([`outlet`]), at a cliff on a ledge of its own: a way into the hall that is flown
//! or thrown up to from outside, and walked to from within.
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
//! **Bouncers.** Where high ground stands near over low and is far to walk to
//! from there, or nothing walks to it at all, a bouncer at the foot of the wall
//! throws a player up to it ([`Island::bounced`]). How far a walk is, is told
//! from the land a few tiles apart and the ways ([`Walks`]), and tiles are read only where a throw is
//! laid. No point is drawn to have one and no island is given a number of them. The
//! halls have them by the same rule, where the roof is clear of the throw.
//! One may throw up to what is flown to, which is then come to either way. Nothing
//! grows on the way one throws.
//!
//! One may stand in a way's place ([`Island::thrown`]): where the way up to
//! a point turns, and nothing goes on from there, it is
//! taken up again once the tree is whole, and a player is thrown up. So no
//! climb is folded into a cliff for one shelf, and what cannot be thrown, a
//! wagon or a herd, is kept from no more than that shelf. Where no throw comes
//! up to it on the finished land the way stands after all.
//!
//! A point that stands over the land beside it with no room for a line makes ground
//! all the same ([`Island::risen`]), and where that is more than a throw up, a line of
//! **benches** goes up to it: a line of the tree with no slopes, each terrace a throw
//! over the last ([`stair`]). It is far shorter than a climb, so there is room for one
//! where there is none for that. No bouncer is laid for it by a rule of its own: the
//! benches are ground, and those find it. What they do not come up to makes none.
//!
//! The sea is the ground below zero, with its surface at zero.

use std::cell::{OnceCell, RefCell};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet, VecDeque};
use std::f64::consts::PI;
use std::sync::OnceLock;

use common::corner::{parted, Bend};
use common::den::Habitat;
use common::exact::Exact;
use common::grid::{walked, HEADROOM, JUMP};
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
const STEEP: f64 = 0.57;
const LEG: f64 = 50.0;

/// How far either side of a line the slope between two of its terraces is whole,
/// fewest and most, and how far past that it closes into the cliff between them,
/// in tiles.
const PASS: [f64; 2] = [3.5, 7.0];
const FAN: f64 = 9.0;

/// How near two lines of the tree come to each other, in tiles, and how steeply
/// they climb: as far apart as joins the most, and nearer, and at last steeper,
/// only for a point nothing comes to otherwise. How
/// near one comes to the hill over a cavern.
const ASIDE: [(f64, f64); 4] = [(16.0, CLIMBS), (11.0, CLIMBS), (7.0, CLIMBS), (7.0, STEEP)];
const HELD: f64 = 6.0;

/// How far past the wall of a chamber its mouth may stand, in tiles, and how
/// wide the ground before one is: half that far from the wall the hill rises.
const MOUTH: [f64; 5] = [10.0, 14.0, 19.0, 26.0, 34.0];
const DOOR: f64 = 5.0;

/// How far the tunnel of a mouth the land lies over runs on to come out, in tiles, at
/// the most.
const BORED: i32 = 90;

/// How far a second mouth of one hall stands from the first, in tiles.
const SECOND: f64 = 32.0;

/// How far about a point no way but its own runs, in tiles: the middle of
/// its flat. How many shapes [`climb`] makes a way in.
const CORE: f64 = 6.0;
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

/// How far inside the shore a way turns and a cavern's hill stands, and how far a line
/// of the tree runs everywhere along it and the mouth of a hall lies, at the least, in
/// tiles: what is nearer than a line may be is the shore's own ground.
const INSHORE: f64 = 20.0;
const INLAND: f64 = 8.0;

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

/// How far about a peak the ground stands level.
pub(crate) const SUMMIT: f64 = 7.0;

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
/// over its headroom the rock stands at a way's middle. How far from a
/// point a way winds round it inside the rock under it.
const APART: f64 = (HEADROOM + 2) as f64;
const ARCH: f64 = 4.0;
const WIND: f64 = 7.5;

/// How far off a way's line a place may lie and still be right under
/// or over it, in tiles.
const STACK: f64 = 1.5;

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

/// How far off its middle the wall of a chamber stands at the most, in tiles.
pub(crate) const CHAMBER_WIDE: [f64; 2] = [8.0, 18.0];

/// How far a hall's wall wanders in and out, and over how near a wall of one
/// chamber and of another it runs from the one into the other, in tiles.
const FRAYED: f64 = 2.0;
const BLENT: f64 = 6.0;

/// From how many places round the wall of a chamber a cavern's hill is held up,
/// and how steeply that hill falls from its brow, in levels a tile.
const RIM: usize = 6;
const FALLS: f64 = 0.8;

/// How steeply a chamber's roof rises in from its wall, in levels a tile, and
/// how tall the slabs it hangs in are, as near as cuts it whole, in levels.
const VAULT: f64 = 2.0;
const HANGS: f64 = 7.0;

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

/// How many levels of land there are over the air of a room at the least: the
/// rock, and what the land's ledges stand under the ground they are cut from.
const ROOFED: f64 = THICK as f64 + OVER;

/// The side of the buckets ways are found by, in tiles.
const BUCKET: f64 = 24.0;

/// How far into a crag every slot is rock, its core, which no one walks
/// into, and how far in its scattered edge begins: one at its middle and
/// nought at its edge.
const CRAG_CORE: f64 = 0.8;
const SCATTER: f64 = 0.08;

/// How near a peak ground lies to be a range's, and how near a river to
/// be a river's, in tiles.
const RANGE: f64 = 70.0;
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

/// How near a line of benches comes to a line of the tree, and how far it is from the
/// middle of one bench to the middle of the next at the least, in tiles: each pair for a
/// point the ones before find no line to. And how far the line of one bench ends from
/// where the next begins: a bouncer stands between, clear of either.
const BENCHES: [(f64, f64); 5] = [(16.0, 20.0), (11.0, 20.0), (7.0, 20.0), (11.0, 16.0), (7.0, 16.0)];
const CLIFF: f64 = 12.0;

/// How many places a throw up to a point in a way's stead is looked for at.
const TRIED: usize = 60;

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

/// A chamber of a cavern: its landing, at its middle, how far off that its wall
/// stands at the most, in tiles, and how many levels over it the rock, at the
/// most.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Chamber {
    pub landing: Point,
    pub wide: f64,
    pub tall: f64,
}

/// A cavern of the cloud: a few chambers in the rock, drawn about one place,
/// each at a height of its own.
///
/// It lies in the land where that stands a roof over all its landings, and
/// changes nothing of it. Where it does not, the cavern is ground: the land
/// stands over each chamber as high as its roof asks, and over the highest is
/// its [`Cavern::brow`], a point like any other. Either way a chamber is hollow
/// as far as land stands over it. Those that meet are one hall ([`Hall`]), and
/// the ways join those that do not.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Cavern {
    pub chambers: Vec<Chamber>,
}

impl Chamber {
    /// How far in from its wall a place lies, the wall as it runs before it
    /// wanders: under nought past it.
    fn within(&self, (x, y): (f64, f64)) -> f64 {
        self.wide - FRAYED - (x - self.landing.x).span(y - self.landing.y)
    }

    /// Whether a place lies as near as the wall of its hall may stand.
    fn holds(&self, place: (f64, f64)) -> bool {
        self.within(place) >= -FRAYED - BLENT / 4.0
    }

    /// The height the rock over it begins at so far in from its wall, under
    /// land and over a floor that let it: a headroom over its own at the wall,
    /// and from there up to its whole height in a few tall slabs, as a face of
    /// the land is cut.
    fn lid(&self, within: f64) -> f64 {
        let rise = self.tall - HEADROOM as f64;
        let slab = rise / (rise / HANGS).round().max(1.0);
        self.landing.z + HEADROOM as f64 + slab * ((VAULT * within).clamp(0.0, rise) / slab).round()
    }

    /// The height the land over it stands at where that is its own.
    fn roof(&self) -> f64 {
        self.landing.z + self.tall + ROOFED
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

    /// Whether two are one hall: no wall stands between them, nor rock between
    /// the roof of the one and the floor of the other.
    fn meets(&self, other: &Chamber) -> bool {
        let under = |a: &Chamber, b: &Chamber| a.landing.z < b.landing.z + b.tall + THICK as f64;
        (self.landing.x - other.landing.x).span(self.landing.y - other.landing.y) < self.wide + other.wide + 1.0 && under(self, other) && under(other, self)
    }
}

impl Cavern {
    /// What each hill stands over: a cavern, or all those together whose chambers lie
    /// over or beside each other in the plan, at whatever heights. Two hills there would
    /// each have the other's ground, in strips.
    fn hilled(caverns: &[Cavern]) -> Vec<Cavern> {
        let by = |a: &Chamber, b: &Chamber| (a.landing.x - b.landing.x).span(a.landing.y - b.landing.y) < a.wide + b.wide;
        caverns.iter().fold(Vec::new(), |hills: Vec<Cavern>, cavern| {
            let (one, mut hills): (Vec<_>, Vec<_>) = hills.into_iter().partition(|hill| hill.chambers.iter().any(|a| cavern.chambers.iter().any(|b| by(a, b))));
            hills.push(Cavern { chambers: one.into_iter().flat_map(|hill| hill.chambers).chain(cavern.chambers.iter().copied()).collect() });
            hills
        })
    }

    /// The point of the open ground over it: on the land over the chamber whose
    /// roof is highest, as high as that roof asks, or as the `land` stands there
    /// that the points alone make where that is higher.
    fn brow(&self, land: impl Fn((f64, f64)) -> f64) -> Point {
        let high = self.chambers.iter().max_by(|a, b| a.roof().total_cmp(&b.roof())).expect("a cavern has a chamber");
        Point { z: high.roof().max(land((high.landing.x, high.landing.y))), wide: SUMMIT, ..high.landing }
    }

    /// The places the hill over it runs out to from its `brow`, all of it as high
    /// as that: over the middle of each chamber, and round it at its wall where a
    /// hill that fell from the brow would still cover the chamber ([`FALLS`]).
    /// None where a point of `cloud` lies nearer or its flat may reach, nor out by
    /// the shore.
    ///
    /// So how a hall is entered is what was drawn: one low or close about its
    /// brow is shut in the hill but for its mouths, and one that stands high or far
    /// out in it, or by a landing or the sea, is open at that side.
    fn held(&self, brow: &Point, cloud: &Cloud) -> Vec<(f64, f64)> {
        let mut held = Vec::new();
        for chamber in &self.chambers {
            let (x, y) = (chamber.landing.x, chamber.landing.y);
            let nearest = |&(px, py): &(f64, f64)| cloud.points.iter().all(|p| (p.x - px).span(p.y - py) >= chamber.wide.max(p.wide * EDGE[1] + SHOULDER)) && cloud.inside((px, py)) >= INSHORE;
            let covers = |&(x, y): &(f64, f64)| brow.z - FALLS * (x - brow.x).span(y - brow.y) >= chamber.over() + OVER;
            held.push((x, y));
            held.extend((0..RIM).map(|k| bearing(k, RIM)).map(|(ux, uy)| (x + ux * chamber.wide, y + uy * chamber.wide)).filter(nearest).filter(covers));
        }
        held
    }
}

/// What an island is solved from, and all it is solved from: the cell it
/// is seated in and the tile its seat stands on, the seed its noises
/// take, its biome, its points, the peaks before the landings, its caverns, the
/// outline of its shore counted anticlockwise, how much further than elsewhere
/// its country slopes and its ledges jut, as what is added to the noise of each,
/// and what its bouncers are laid by. What it is drawn from is [`crate::compose`]'s. The server holds an island's cloud and sends it; whoever holds
/// the cloud solves the same island.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Cloud {
    pub cell: CellId,
    pub centre: (i32, i32),
    pub seed: u64,
    pub biome: Biome,
    pub points: Vec<Point>,
    pub caverns: Vec<Cavern>,
    pub shore: Vec<(f64, f64)>,
    pub slopes: f64,
    pub juts: f64,
    /// What its bouncers are laid by.
    pub bounds: throw::Bounds,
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

/// What a stretch of ground lies about, and takes its height from: a point, a
/// leg of a line of the tree, or the run of the sea's bed from a place of the
/// shore down to the floor off it.
struct Run {
    from: Site,
    to: Site,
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

/// A plateau by a place: the spot of its run the place lies nearest, the
/// height there, how far off it is, whether a wall stands round it, whether
/// it is walked along, and which of the ground's runs it is.
#[derive(Clone, Copy)]
struct Stood {
    x: f64,
    y: f64,
    z: f64,
    far: f64,
    walled: bool,
    tree: bool,
    run: u32,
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

/// Ground resolved through sites: what its plateaus stand about, and
/// those a place in each bucket of it may lie near.
struct Ground {
    runs: Vec<Run>,
    buckets: HashMap<(i32, i32), Vec<u32>>,
}

/// A place and a height.
type At = (f64, f64, f64);

/// How many ways round a plateau is looked at for what meets it.
const COMPASS: usize = 90;

/// The way the `k`th of `count` bearings round a place points.
fn bearing(k: usize, count: usize) -> (f64, f64) {
    let turn = 2.0 * PI * k as f64 / count as f64;
    (turn.cosine(), turn.sine())
}

/// What the solves of an island before this one settled, each by its place among
/// the points or the chambers: the points to be walked to and not flown to; those
/// whose line stands though it turns to and fro, since no throw comes up to them;
/// those a lake lies over, which no line goes on from; those that stood with no line and
/// no throw came up to, which make no ground; and the chambers no tunnel
/// comes to from another, which want a mouth of their own.
#[derive(Default)]
struct Settled {
    walked: Vec<usize>,
    climbed: Vec<usize>,
    wet: Vec<usize>,
    missed: Vec<usize>,
    shut: Vec<usize>,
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
/// ends midway there, past the edge of its flat.
fn gap(p: &Point) -> f64 {
    2.0 * p.wide * EDGE[1] + SHOULDER
}

impl Stand {
    /// How the point `i` of `points` stands to be flown to on `ground`, the
    /// ground through them alone. None where no land beside it lies
    /// low enough, or another point or the hill over a cavern, which runs out to
    /// `held`, stands in the gap. A spring's is
    /// always walked to: its water would run down the wall.
    fn of(points: &[Point], i: usize, held: &[(f64, f64)], ground: &Ground) -> Option<Self> {
        let p = &points[i];
        if p.kind == Kind::Spring {
            return None;
        }
        let out = gap(p);
        let foot = Self::round(p, out).into_iter().map(|(x, y)| ground.at(x, y)).filter(|&z| z >= STRAND).fold(f64::INFINITY, f64::min);
        let free = points.iter().enumerate().filter(|&(j, _)| j != i).all(|(_, other)| {
            let between = if other.z > p.z - WALL { GAP } else { 0.0 };
            (p.x - other.x).span(p.y - other.y) >= (out + gap(other)) / 2.0 + between
        });
        let free = free && held.iter().all(|&(x, y)| (p.x - x).span(p.y - y) >= out + GAP);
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
    /// The ground about `runs`, to be read as far as `past` tiles past the last
    /// of them.
    fn of(runs: Vec<Run>, past: f64) -> Self {
        let ends = || runs.iter().flat_map(|run| [run.from, run.to]);
        let span = |of: fn(&Site) -> f64| {
            let (low, high) = ends().map(|site| of(&site)).fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), at| (low.min(at), high.max(at)));
            ((low - past) / PLOT).floor() as i32..=((high + past) / PLOT).floor() as i32
        };
        // A place in a bucket lies within half across it of its centre.
        let reach = PLOT * std::f64::consts::SQRT_2 + REACHES;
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

    /// Whether a place lies inside the shore of all by it that runs down to the sea's
    /// floor, so land stands there clear of the sea.
    fn inland(&self, x: f64, y: f64) -> bool {
        let found = self.buckets.get(&((x / PLOT).floor() as i32, (y / PLOT).floor() as i32));
        let inside = |run: &Run| (x - run.from.x) * (run.to.x - run.from.x) + (y - run.from.y) * (run.to.y - run.from.y) <= 0.0;
        found.is_some_and(|found| found.iter().map(|&k| &self.runs[k as usize]).all(|run| run.to.z >= STRAND || inside(run)))
    }

    /// The plateaus by a place, nearest first: every one whose face the
    /// place may be on, or that may stand between it and one. None past where
    /// it is read, off the cloud's last site, where the sea's floor lies level.
    fn by(&self, x: f64, y: f64) -> Vec<Stood> {
        let Some(found) = self.buckets.get(&((x / PLOT).floor() as i32, (y / PLOT).floor() as i32)) else { return Vec::new() };
        let mut by: Vec<Stood> = found.iter().map(|&k| Stood { run: k, ..self.runs[k as usize].by(x, y) }).collect();
        let reach = by.iter().map(|stood| stood.far).fold(f64::INFINITY, f64::min) + REACHES;
        by.retain(|stood| stood.far <= reach);
        by.sort_by(|a, b| a.far.total_cmp(&b.far));
        by
    }

    /// Where a flight to `to` may leave the ground, on the line from there
    /// to over `from`: the first land met going up from `to` as steeply as
    /// a flight falls, a clear height over all it passes. None where that
    /// line is over `from` when it comes to it. Whoever stands on the brow
    /// over the place flies clear of all between.
    fn launch(&self, to: At, from: (f64, f64)) -> Option<At> {
        let far = (from.0 - to.0).span(from.1 - to.1);
        let mut out = GAP;
        while out < far + GAP {
            let (x, y, z) = (to.0 + (from.0 - to.0) * out / far, to.1 + (from.1 - to.1) * out / far, to.2 + OVER + FLIGHT * out);
            if self.at(x, y) >= z {
                return Some((x, y, z));
            }
            out += 1.0;
        }
        None
    }

    /// Whether the plateau about `p` stands a wall over every plateau
    /// that meets it, all the way round.
    fn alone(&self, p: &Point) -> bool {
        (0..COMPASS).map(|k| bearing(k, COMPASS)).all(|(ux, uy)| {
            let met = (1..).map(|out| self.by(p.x + ux * out as f64, p.y + uy * out as f64)).find_map(|by| match by.first() {
                Some(own) if (own.x, own.y) == (p.x, p.y) => None,
                other => Some(other.is_none_or(|other| p.z - other.z >= WALL)),
            });
            met.expect("a plateau ends")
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
fn lain(by: &[Stood]) -> f64 {
    stands(by, 0.0, |plain| High { stands: plain, plain }, |brow, foot| Face::between(brow, foot, 1.0).come(0.0)).stands
}

/// How far off the nearest line of the tree a place lies, among the plateaus
/// `by` it, the nearest first.
fn off_line(by: &[Stood]) -> f64 {
    by.iter().find(|stood| stood.tree).map_or(f64::INFINITY, |stood| stood.far)
}

impl Run {
    /// The run from one site to another, sloping evenly between their heights.
    fn between(from: Site, to: Site) -> Self {
        Run { from, to, tree: false, slope: None }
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
        let (dx, dy) = (self.to.x - self.from.x, self.to.y - self.from.y);
        let along = (((x - self.from.x) * dx + (y - self.from.y) * dy) / (dx * dx + dy * dy).max(1e-12)).clamp(0.0, 1.0);
        let (sx, sy) = (self.from.x + dx * along, self.from.y + dy * along);
        let far = (x - sx).span(y - sy);
        let z = self.slope.map_or(self.from.z + (self.to.z - self.from.z) * along, |slope| slope.at(slope.gone + along * dx.span(dy), far));
        Stood { x: sx, y: sy, z, far, walled: self.from.walled, tree: self.tree, run: 0 }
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
/// toward every lower one, and the ground is the highest standing at the
/// place: so plateaus of one height are one, and where three meet the
/// ground is one height whichever the place is nearest. The sea's floor
/// where there is none.
fn stands(by: &[Stood], out: f64, height: impl Fn(f64) -> High, share: impl Fn(&Stood, &Stood) -> f64) -> High {
    let sea = High { stands: f64::NEG_INFINITY, plain: f64::NEG_INFINITY };
    let ground = by.iter().fold(sea, |ground, brow| ground.max(stood(brow, by, ground, out, &height, &share)));
    if ground.stands.is_finite() { ground } else { High { stands: -DEPTH, plain: -DEPTH } }
}

/// The height the plateau `brow` alone stands at, at the place, as [`stands`]
/// has it: down its faces toward every lower one `by` there. No more is asked
/// once it is no higher than `ground`.
fn stood(brow: &Stood, by: &[Stood], ground: High, out: f64, height: impl Fn(f64) -> High, share: impl Fn(&Stood, &Stood) -> f64) -> High {
    let top = height(brow.z);
    let mut stood = top;
    for foot in by.iter().filter(|foot| foot.z < brow.z) {
        if stood.stands <= ground.stands {
            break;
        }
        // No face is wider than this: past it, whichever way its edges are moved, the
        // nearer has all.
        let apart = (brow.x - foot.x).span(brow.y - foot.y).max(1e-9);
        let up = up(brow, foot, apart);
        let come = if 2.0 * (up.abs() - out.abs()) >= WIDEST.min(SLOPE * apart) { f64::from(up > 0.0) } else { share(brow, foot) };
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
fn terraced(by: &[Stood], treads: &Treads, out: f64) -> f64 {
    treads.stands(by, out).stands.max(1.0)
}

/// The heights over `land` that the plateaus `by` a place stand at there with
/// their slabs' edges up to `jut` tiles further out, in steps of no more than
/// [`NARROW`], the lowest first: each plateau's own, one lower than another
/// too, or its slabs would be a hole under that one's.
fn slabs(by: &[Stood], treads: &Treads, land: High, jut: f64) -> Vec<High> {
    let last = (jut / NARROW).ceil().max(1.0) as i32;
    let mut heights = Vec::new();
    for brow in by {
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
    /// The same among the plateaus `by` the place, the ledges melted where a line
    /// of the tree passes, which is walked.
    fn by_line(self, by: &[Stood]) -> Self {
        Treads { risen: self.risen * smoothstep((off_line(by) - PASS[0]) / SHOULDER), ..self }
    }

    /// The height the land stands at whose plateau is at `height`.
    fn tread(&self, height: f64) -> f64 {
        let stepped = TREAD * ((height + self.roll + self.wander * TREAD.min(SWAY)) / TREAD).round();
        height + self.roll + self.risen * (stepped - height - self.roll)
    }

    fn high(&self, plain: f64) -> High {
        High { stands: self.tread(plain), plain }
    }

    /// The land among the plateaus `by` the place, its slabs' edges `out` tiles
    /// further out.
    fn stands(&self, by: &[Stood], out: f64) -> High {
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
    /// The halls of `caverns`, with no floor to them yet.
    fn all(caverns: &[Cavern]) -> Vec<Self> {
        let halls = caverns.iter().flat_map(|cavern| &cavern.chambers).fold(Vec::new(), |halls: Vec<Vec<Chamber>>, chamber| {
            let (one, mut halls): (Vec<_>, Vec<_>) = halls.into_iter().partition(|chambers| chambers.iter().any(|other| other.meets(chamber)));
            halls.push(one.into_iter().flatten().chain([*chamber]).collect());
            halls
        });
        halls.into_iter().map(|chambers| Hall { floor: Stretch::of(Vec::new(), Ground::of(Vec::new(), 0.0), &[]), chambers }).collect()
    }

    /// The same hall with its floor, ground about its landings and those `ways`
    /// that run in it, as the open ground is about its tree. One well under the
    /// floor its landings make runs beneath it, and one a span's height over that
    /// is a span of rock across the hall. `legs` are all those under ground. A
    /// landing that is `dropped`, drawn so near over or under another that no tunnel
    /// comes to it, makes no ground of it, and its chamber is more room to the other.
    fn floored(self, ways: &[Vec<At>], legs: &[[Site; 2]], dropped: &[Point], seed: u64) -> Self {
        let stands = |p: &Point| dropped.iter().all(|other| (other.x, other.y) != (p.x, p.y));
        let points: Vec<Point> = self.chambers.iter().map(|chamber| chamber.landing).filter(stands).collect();
        let landings = || points.iter().map(|p| (strayed((p.x, p.y), seed), p.z)).map(|(at, z)| Run::level(at, at, z));
        let bare = Ground::of(landings().collect(), CHAMBER_WIDE[1] + STRAY);
        let on = |&(x, y, z): &At| self.over((x, y)).is_some_and(|over| z < over) && {
            let (px, py) = strayed((x, y), seed);
            (-APART..SPAN).contains(&(z - bare.at(px, py)))
        };
        let site = |&(x, y, z): &At| {
            let (px, py) = strayed((x, y), seed);
            Site::at((px, py, z))
        };
        let run = ways.iter().flat_map(|way| way.windows(2)).filter(|leg| leg.iter().all(on)).map(|leg| Run { tree: true, ..Run::between(site(&leg[0]), site(&leg[1])) });
        let ground = Ground::of(landings().chain(run).collect(), CHAMBER_WIDE[1] + STRAY);
        Hall { floor: Stretch::of(points, ground, legs), chambers: self.chambers }
    }

    /// The height the rock over a place of it begins at ([`Chamber::lid`]).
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
        (within + frayed > 0.0).then(|| near().map(|chamber| chamber.lid(chamber.within((x, y)) + frayed)).fold(f64::NEG_INFINITY, f64::max))
    }

    /// The lowest a way passes over all of it that a place lies in, none where
    /// one lies past its walls.
    fn over(&self, place: (f64, f64)) -> Option<f64> {
        self.chambers.iter().filter(|chamber| chamber.holds(place)).map(Chamber::over).reduce(f64::max)
    }

    /// Whether the headroom over its floor and rock lie between two heights at
    /// a place.
    fn parts(&self, place: (f64, f64), low: f64, high: f64) -> bool {
        let under = self.chambers.iter().filter(|chamber| chamber.holds(place)).map(Chamber::under).fold(f64::INFINITY, f64::min);
        self.over(place).is_some_and(|over| (under..over).contains(&low) && high >= over)
    }

    /// Whether `way` runs in it on its floor alone, or as a bridge: every leg of
    /// it turns or ends in a chamber, no more than a jump over the landing
    /// there, or passes well under or over all it comes to. So none winds up
    /// through the air of the hall.
    fn clear(&self, way: &[At]) -> bool {
        let stands = |end: &At| self.chambers.iter().any(|chamber| chamber.holds(flat(*end)) && (chamber.under()..=chamber.landing.z + JUMP as f64).contains(&end.2));
        way.windows(2).filter(|leg| !leg.iter().any(stands)).all(|leg| {
            self.chambers.iter().all(|chamber| {
                let comes = within((chamber.landing.x, chamber.landing.y), chamber.wide + ROAD + 1.0, leg[0], leg[1]);
                comes.is_none_or(|heights| heights.iter().all(|&height| height <= chamber.under()) || heights.iter().all(|&height| height >= chamber.over()))
            })
        })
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
    /// Its open ground, the points on it the cloud's own, after them the brows of
    /// its caverns, and after those the mouths of its halls.
    open: Stretch,
    /// Its rooms in the rock.
    pub halls: Vec<Hall>,
    /// The ways the solver laid, each a chain of places and heights: the tunnels,
    /// and after them the lines of the tree, the last of them to the shore.
    pub ways: Vec<Vec<(f64, f64, f64)>>,
    /// The points nothing comes to, each by its place in [`Island::points`], drawn
    /// where no line has the room beside those of others and no throw comes up. They
    /// make no ground, and the
    /// land there is what lies beside them, but for a cavern's brow, which is its roof.
    pub left: Vec<usize>,
    /// The points no way has the room to come to that stand over the land beside them,
    /// each by its place in [`Island::points`]: those of the cloud, which bouncers alone
    /// throw up to, and after them the mouths that are a ledge on a cliff.
    pub risen: Vec<usize>,
    /// The points no way comes to, each by its place in [`Island::points`],
    /// and a place it is flown to from.
    pub flights: Vec<(usize, (f64, f64, f64))>,
    /// The points a bouncer throws up to in a way's place, each by its place in
    /// [`Island::points`], and the bouncer.
    pub thrown: Vec<(usize, Bouncer)>,
    /// All its bouncers, and the tiles nothing grows on for them, each with its level.
    pub bouncers: Vec<Bouncer>,
    bare: HashSet<(i32, i32, i32)>,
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
        let biome = biome::biome(cell, seed);
        let Composed { mut points, mut caverns, shore, slopes, juts } = compose(&character(cell, seed), &h, &near, &bent);
        biome::raise(&mut points, &mut caverns, biome);
        biome::wood(&mut points, biome, &h);
        Some(Cloud { cell, centre, seed: (h(draw::SEED) * u64::MAX as f64) as u64, biome, points, caverns, shore, slopes, juts, bounds: throw::Bounds::default() })
    }

    /// How far inside the shore a place lies, in tiles, and less than nought off it.
    fn inside(&self, place: (f64, f64)) -> f64 {
        shored(&self.shore, place).0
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
    ///
    /// What is flown to is read again off the finished island: one a way
    /// or a lake came to the top of, or that no flight is left to, is
    /// walked to after all, and the island solved again; and so is one no
    /// throw comes up to in its way's place. One that has no way either makes no ground.
    /// A cavern the finished land stands no roof over holds
    /// it up itself, and the island is solved again. Points are only ever given
    /// up to be walked to, and caverns to be ground, so this ends.
    pub fn solve(cloud: Cloud) -> Self {
        let mut settled = Settled::default();
        loop {
            let Some((mut island, thrown, through)) = Self::raised(cloud.clone(), &mut settled) else { continue };
            island.water = island.flooded();
            let drowned = island.drowned();
            if !drowned.is_empty() {
                settled.walked.extend(drowned);
                continue;
            }
            let under: Vec<usize> = through.into_iter().filter(|&i| island.under_water(i)).collect();
            if !under.is_empty() {
                settled.wet.extend(under);
                continue;
            }
            // Its tiles are grown once the rest is settled, and the water poured again
            // over what they came to be.
            island.grown = island.grow();
            island.water = island.flooded();
            island.fords = island.forded();
            let mut read = Read::new(&island);
            let mut walks = Walks::of(&island, &mut read);
            let (made, missed) = island.thrown_up(thrown, &mut walks, &mut read);
            if missed.is_empty() {
                let mut bouncers: Vec<(On, Bouncer)> = made.iter().map(|&(_, bouncer)| (On::Open, bouncer)).collect();
                bouncers.extend(island.bounced(&mut walks, &mut read));
                let unmet: Vec<usize> = island.risen.iter().copied().filter(|&i| i < island.cloud.points.len() && !walks.comes(&island, &island.points()[i])).collect();
                if !unmet.is_empty() {
                    settled.missed.extend(unmet);
                    continue;
                }
                let over = bouncers.iter().flat_map(|(on, bouncer)| near(bouncer.tile, 1).chain(island.over(bouncer)).map(|tile| (*on, tile))).collect::<Vec<_>>();
                let bare = over.into_iter().filter_map(|(on, tile)| Some((tile.0, tile.1, read.level(on, tile)?))).collect();
                let bouncers = bouncers.into_iter().map(|(_, bouncer)| bouncer).collect();
                island.bare = bare;
                (island.thrown, island.bouncers) = (made, bouncers);
                return island;
            }
            settled.climbed.extend(missed);
        }
    }

    /// The points of its open ground: its cloud's, after them the brows of the hills over
    /// its caverns, and after those the mouths of its halls.
    pub fn points(&self) -> &[Point] {
        &self.open.points
    }

    /// The dry ground and the ways of `cloud`, by what is `settled` of it, with
    /// what this settles added; the points whose line was taken up again for a
    /// bouncer; and those that others are come to through. None where one flown to
    /// does not stand so on it, or a chamber wants a mouth of its own.
    ///
    /// All of it is laid in the plan the ground is read by ([`strayed`]) but the
    /// tunnels, whose tiles are read where they lie.
    fn raised(cloud: Cloud, settled: &mut Settled) -> Option<(Self, Vec<usize>, Vec<usize>)> {
        let (centre, cell, seed) = (cloud.centre, cloud.cell, cloud.seed);
        let placed = |p: &Point| {
            let (x, y) = strayed((p.x, p.y), seed);
            Point { x, y, ..*p }
        };
        let spot = |p: &Point| (p.x, p.y, p.z);
        // The shore, a walk up from the sea, and the floor off it.
        let count = cloud.shore.len();
        let shore = || (0..count).map(|k| {
            let ((x, y), before, after) = (cloud.shore[k], cloud.shore[(k + count - 1) % count], cloud.shore[(k + 1) % count]);
            let (ox, oy) = (after.1 - before.1, before.0 - after.0);
            let far = ox.span(oy).max(1e-9);
            Run::between(Site::at((x, y, STRAND)), Site::at((x + SHELF * ox / far, y + SHELF * oy / far, -DEPTH)))
        });
        let alone = |p: &Point| Run::level(flat(spot(p)), flat(spot(p)), p.z);
        let drawn = Ground::of(shore().chain(cloud.points.iter().map(placed).map(|p| alone(&p))).collect(), WIDEST);
        let land = |place: (f64, f64)| {
            let (x, y) = strayed(place, seed);
            drawn.at(x, y)
        };
        // The points of the open ground, and the hill over each cavern or few: legs from
        // its brow, by the brow's place among them.
        let halls = Hall::all(&cloud.caverns);
        let rooms: Vec<(usize, Chamber)> = halls.iter().enumerate().flat_map(|(h, hall)| hall.chambers.iter().map(move |&chamber| (h, chamber))).collect();
        let hilled = Cavern::hilled(&cloud.caverns);
        let brows: Vec<Point> = hilled.iter().map(|cavern| cavern.brow(land)).collect();
        let mouths = mouths(&cloud, &rooms, &settled.shut, land);
        let open: Vec<Point> = cloud.points.iter().chain(&brows).chain(mouths.iter().map(|(_, mouth)| mouth)).copied().collect();
        let points: Vec<Point> = open.iter().map(placed).collect();
        let hills: Vec<(usize, Vec<[(f64, f64); 2]>)> = hilled.iter().zip(&brows).zip(cloud.points.len()..).map(|((cavern, brow), i)| {
            let top = flat(spot(&points[i]));
            (i, cavern.held(brow, &cloud).into_iter().flat_map(|at| broken([top, strayed(at, seed)], &points[..cloud.points.len()])).collect())
        }).collect();
        let hill = || hills.iter().flat_map(|(i, legs)| legs.iter().map(|leg| Run { tree: false, ..Run::level(leg[0], leg[1], points[*i].z) }));
        let bare = Ground::of(shore().chain(points.iter().map(alone)).chain(hill()).collect(), WIDEST);
        // The points that may be flown to, and from which others and how
        // far: from the plateaus the lines up from it come to. Neither a brow is
        // nor a mouth: the gap round it would be cut into the hall.
        let held: Vec<(f64, f64)> = hills.iter().flat_map(|(_, legs)| legs.iter().flatten().copied()).collect();
        let stands: Vec<(Stand, Vec<(usize, f64)>)> = (0..cloud.points.len())
            .filter(|i| !settled.walked.contains(i))
            .filter_map(|i| Stand::of(&points, i, &held, &bare))
            .map(|stand| {
                let p = &points[stand.point];
                let higher = points.iter().filter(|other| other.z > p.z + OVER);
                let mut from: Vec<(usize, f64)> = higher
                    .filter_map(|other| bare.launch(spot(p), (other.x, other.y)))
                    .filter_map(|(x, y, _)| {
                        let own = *bare.by(x, y).first()?;
                        Some((points.iter().position(|p| (p.x, p.y) == (own.x, own.y))?, (x - p.x).span(y - p.y)))
                    })
                    .collect();
                from.sort_by(|a, b| a.1.total_cmp(&b.1));
                (stand, from)
            })
            .collect();

        // The tree through the points and down to the shore that asks the least.
        // A line turns well inside the shore: the ground past it is the sea's.
        let kept = |(x, y): (f64, f64)| {
            let (inside, (ux, uy)) = shored(&cloud.shore, (x, y));
            let short = (INSHORE - inside).max(0.0);
            (x + ux * short, y + uy * short)
        };
        let asks = |a: At, b: At| (a.0 - b.0).span(a.1 - b.1).max((a.2 - b.2).abs() / CLIMBS);
        let at = |place: At| points.iter().position(|p| flat(spot(p)) == flat(place));
        let wide = |place: At| at(place).map(|i| points[i].wide);
        // How far from its first place a line is level: as far as a point is wide, and
        // from a brow until it is off the hill, so none of the hill stands over it.
        let level = |line: &[(f64, f64)]| match points.iter().position(|p| (p.x, p.y) == line[0]) {
            Some(i) => hills.iter().find(|hill| hill.0 == i).map_or(points[i].wide, |(_, legs)| {
                let on = |&far: &f64| legs.iter().any(|leg| off_leg(part(line, far, f64::INFINITY)[0], leg[0], leg[1]).0 < HELD);
                (0..=(long(line) / DOOR) as i32).map(|k| k as f64 * DOOR).filter(on).last().map_or(0.0, |far| far + DOOR)
            }),
            None => DOOR / 2.0,
        };
        let levels = |line: &[At]| {
            let there: Vec<(f64, f64)> = line.iter().copied().map(flat).collect();
            [level(&there), level(&there.iter().rev().copied().collect::<Vec<_>>())]
        };
        let stepped = |line: &[At]| terraces(line, levels(line), seed);
        // A line keeps off the hills, but for its leg from the brow of one, which is
        // as good as a leg of that hill until it is off it.
        let off_hills = |line: &[At]| {
            let ends = [flat(line[0]), flat(line[line.len() - 1])];
            let hill = ends.map(|end| hills.iter().any(|(i, _)| flat(spot(&points[*i])) == end));
            let off = || {
                let steps = stepped(line);
                let ends = [&steps[0], &steps[steps.len() - 1]].map(|step| long(&step.path));
                ends.into_iter().zip(levels(line)).zip(hill).all(|((long, level), hill)| !hill || long >= level - 0.01)
            };
            hills.iter().flat_map(|(i, legs)| legs.iter().map(move |leg| (*i, leg))).filter(|(_, leg)| leg[0] != leg[1]).all(|(i, &[c, d])| {
                let room = ends.iter().map(|&end| 0.8 * off_leg(end, c, d).0).filter(|&off| off > 0.0).fold(HELD, f64::min);
                line.windows(2).map(|leg| [flat(leg[0]), flat(leg[1])]).filter(|leg| !leg.contains(&flat(spot(&points[i])))).all(|[a, b]| legs_apart(a, b, c, d) > room)
            }) && (hill == [false; 2] || off())
        };
        // A line stays inside the shore, across a bay too, but for where its own ends
        // lie nearer.
        let ashore = |line: &[At]| {
            let near = [line[0], line[line.len() - 1]].map(|end| cloud.inside(flat(end)) - 0.01).into_iter().fold(INLAND, f64::min);
            strides(line).iter().all(|&place| cloud.inside(flat(place)) >= near)
        };
        // How many throws a climb takes, each a little under the most one goes up.
        let most = (cloud.bounds.high as f64 - OVERSHOT as f64 - 2.0 * ITS).max(HIGH_WALL);
        let throws = |climb: f64| (climb / most).ceil().max(1.0);
        // Each line is the first of `joins`, those asking the least before the rest,
        // that is long enough for its climb and runs clear of every line laid before
        // it, by the room and at the grade of `aside`, and of every point but its own
        // ends: none where no line does.
        //
        // A point is joined by a flight as well, which asks as much as it is
        // long: so one that stands high over all beside it, a long climb up,
        // is flown to where high ground lies nearer than that. It is a join
        // from a point to the one that `stands`.
        //
        // A join no line runs clear for is `shut` for good, since what is laid
        // before it only grows.
        let lay = |lines: &[Vec<At>], flown: &[&Stand], shut: &mut HashSet<[u64; 6]>, (room, grade): (f64, f64), mut joins: Vec<(f64, At, Join)>| {
            joins.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (_, a, join) in joins {
                let (b, grade) = match join {
                    Join::Way(b) => (b, grade),
                    Join::Throws(b, long) => (b, (b.2 - a.2) / long),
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
                let ends = [a.0, a.1, a.2, b.0, b.1, b.2].map(f64::to_bits);
                if shut.contains(&ends) {
                    continue;
                }
                let top = if a.2 > b.2 { a } else { b };
                let about = wide(top).unwrap_or(DOOR) * EDGE[1];
                let shapes = climb(a, b, 0, grade, kept).filter(|line| line.len() == 2).into_iter()
                    .chain(ROUND.into_iter().flat_map(|out| [true, false].map(|left| rounded(a, b, left, about + out, grade, kept))).flatten())
                    .chain((0..SHAPES).filter_map(|shape| climb(a, b, shape, grade, kept)));
                let clear = |line: &Vec<At>| aside(line, lines, &points, room) && ashore(line) && off_hills(line) && flown.iter().all(|stand| stand.clear(&points[stand.point], line));
                if let Some(line) = shapes.into_iter().find(clear) {
                    return Some(Laid::Way(line));
                }
                shut.insert(ends);
            }
            None
        };
        // The tree grown from one point: its lines, the points on it, those of them
        // flown to and the places along its lines another may leave from, the middles
        // of their longer terraces. To each point not yet on it, by a line from a point that
        // is or from anywhere along a line, never from one flown to nor from under a
        // lake, or by a flight from any of them.
        let wet = settled.wet.clone();
        let middles = |line: &[At]| stepped(line).iter().filter(|step| long(&step.path) >= STRIDE).map(Terrace::middle).collect::<Vec<At>>();
        let end = |line: &[At]| points.iter().position(|p| line.last() == Some(&spot(p)));
        let along = |lines: &[Vec<At>]| lines.iter().filter(|line| end(line).is_none_or(|i| !wet.contains(&i))).flat_map(|line| middles(line)).collect::<Vec<At>>();
        let grown = |root: usize, walked: &[usize]| {
            let (mut lines, mut on, mut flown, mut joints) = (Vec::<Vec<At>>::new(), vec![root], Vec::<usize>::new(), Vec::<At>::new());
            let mut shut = HashSet::new();
            let mut asides = ASIDE.into_iter();
            let mut near = asides.next().expect("a room");
            loop {
                let held: Vec<&Stand> = flown.iter().map(|&k| &stands[k].0).collect();
                let foot: Vec<usize> = on.iter().copied().filter(|i| !wet.contains(i) && held.iter().all(|stand| stand.point != *i)).collect();
                let mut joins: Vec<(f64, At, Join)> = Vec::new();
                // Two drawn on one spot at two heights have the ground for one.
                let taken = |i: usize| on.iter().map(|&j| (&points[i], &points[j])).any(|(p, q)| (p.x - q.x).span(p.y - q.y) < DOOR && (p.z - q.z).abs() > JUMP as f64);
                for to in (0..points.len()).filter(|&i| !on.contains(&i) && !taken(i)).map(|i| spot(&points[i])) {
                    joins.extend(foot.iter().map(|&j| spot(&points[j])).chain(joints.iter().copied()).map(|from| (asks(from, to), from, Join::Way(to))));
                }
                for (k, (_, from)) in stands.iter().enumerate().filter(|(_, (stand, _))| !on.contains(&stand.point) && !walked.contains(&stand.point)) {
                    joins.extend(from.iter().find(|(j, _)| on.contains(j)).map(|&(j, far)| (far, spot(&points[j]), Join::Flight(k))));
                }
                match lay(&lines, &held, &mut shut, near, joins) {
                    Some(Laid::Flight(k)) => {
                        on.push(stands[k].0.point);
                        flown.push(k);
                    }
                    Some(Laid::Way(line)) => {
                        on.extend(end(&line));
                        joints.extend(along(std::slice::from_ref(&line)));
                        lines.push(line);
                    }
                    None => match asides.next().filter(|_| on.len() < points.len()) {
                        Some(next) => {
                            near = next;
                            shut.clear();
                        }
                        None => break (lines, on, flown, joints),
                    },
                }
            }
        };
        // A gap no line crosses may leave a point with none. What is flown to
        // nearest that point is given up to be walked to, and the tree grown
        // again, until every point is on it or nothing on it is flown to.
        let mut whole = |root: usize| loop {
            let tree = grown(root, &settled.walked);
            let left = (0..points.len()).find(|i| !tree.1.contains(i)).map(|i| &points[i]);
            let far = |k: usize, left: &Point| {
                let p = &points[stands[k].0.point];
                (p.x - left.x).span(p.y - left.y)
            };
            match left.and_then(|left| tree.2.iter().copied().min_by(|&a, &b| far(a, left).total_cmp(&far(b, left)))) {
                Some(nearest) => settled.walked.push(stands[nearest].0.point),
                None => break tree,
            }
        };
        // A line may wall off a point none comes to yet. The tree is grown
        // again from that point, whose line is then laid with nothing in
        // its room, and the one that comes to the most points stands: to the most
        // brows before that, since a hill stands though nothing comes up to it, where
        // any other point then makes no ground.
        let brow = |i: usize| (cloud.points.len()..cloud.points.len() + brows.len()).contains(&i);
        let comes = |on: &[usize]| (on.iter().filter(|i| brow(**i)).count(), on.len());
        let (mut lines, mut on, mut flown, mut joints, mut roots) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        while let Some(root) = (0..points.len()).find(|i| !on.contains(i) && !roots.contains(i) && !wet.contains(i)) {
            roots.push(root);
            let tree = whole(root);
            if comes(&tree.1) >= comes(&on) {
                (lines, on, flown, joints) = tree;
            }
        }
        // A line that is no straight one, up to a point nothing goes on from,
        // is taken up again for a bouncer. A spring is walked to: what runs
        // from it down the wall would come down on the bouncer. So is a mouth, or
        // no wagon would come into the hall.
        let from_end = |i: usize, line: &[At]| {
            let own = |other: &&Vec<At>| *other.last().expect("a line ends") == spot(&points[i]);
            line[0] == spot(&points[i]) || lines.iter().filter(own).any(|other| middles(other).contains(&line[0]))
        };
        let through: Vec<usize> = (0..points.len()).filter(|&i| lines.iter().any(|line| from_end(i, line))).collect();
        let up = |line: &[At]| {
            let (from, i) = (line[0], end(line)?);
            let turns = line.len() > 2 && points[i].z - from.2 > JUMP as f64 && points[i].kind != Kind::Spring && i < cloud.points.len() + brows.len();
            (turns && !settled.climbed.contains(&i) && !through.contains(&i)).then_some(i)
        };
        let thrown: Vec<usize> = lines.iter().filter_map(|line| up(line)).collect();
        if !thrown.is_empty() {
            let kept: Vec<Vec<At>> = lines.iter().filter(|line| up(line).is_none()).cloned().collect();
            joints = along(&kept);
            lines = kept;
        }
        // And from anywhere on it one more line, to the shore.
        let flown: Vec<&Stand> = flown.into_iter().map(|k| &stands[k].0).collect();
        let foot = on.iter().filter(|i| !thrown.contains(i) && !wet.contains(i) && flown.iter().all(|stand| stand.point != **i)).map(|&i| spot(&points[i]));
        let throwing: Vec<At> = on.iter().filter(|i| !thrown.contains(i) && !wet.contains(i) && **i < cloud.points.len() && flown.iter().all(|stand| stand.point != **i)).map(|&i| spot(&points[i])).chain(joints.iter().copied()).collect();
        let down: Vec<(f64, At, Join)> = foot.chain(joints).flat_map(|from| cloud.shore.iter().map(move |&(x, y)| (x, y, STRAND)).map(move |to| (asks(from, to), from, Join::Way(to)))).collect();
        lines.extend(ASIDE.into_iter().find_map(|near| match lay(&lines, &flown, &mut HashSet::new(), near, down.clone()) {
            Some(Laid::Way(line)) => Some(line),
            _ => None,
        }));

        // The points no line has the room to come to that may still stand: not on the
        // ground of another. A line of benches goes up to each it has the room for, from
        // ground that is walked to.
        let spare = |i: usize| i < cloud.points.len() && !on.contains(&i) && !settled.missed.contains(&i) && on.iter().all(|&j| (points[i].x - points[j].x).span(points[i].y - points[j].y) >= DOOR);
        let mut benches: Vec<(usize, Vec<At>)> = Vec::new();
        for (room, bench) in BENCHES {
            loop {
                let bare = (0..points.len()).filter(|&i| spare(i) && benches.iter().all(|&(j, _)| i != j)).map(|i| spot(&points[i]));
                let joins: Vec<(f64, At, Join)> = bare.flat_map(|to| {
                    let under = throwing.iter().filter(move |from| to.2 - from.2 > HIGH_WALL);
                    under.map(move |&from| (from, throws(to.2 - from.2) * bench)).map(move |(from, long)| ((from.0 - to.0).span(from.1 - to.1).max(long), from, Join::Throws(to, long)))
                }).collect();
                let laid: Vec<Vec<At>> = lines.iter().chain(benches.iter().map(|(_, line)| line)).cloned().collect();
                let Some(Laid::Way(line)) = lay(&laid, &flown, &mut HashSet::new(), (room, CLIMBS), joins) else { break };
                benches.extend(end(&line).map(|i| (i, line)));
            }
        }
        let stairs: Vec<(usize, Vec<Terrace>)> = benches.iter().map(|(i, line)| (*i, stair(line, throws(line[line.len() - 1].2 - line[0].2) as usize))).collect();

        // The ground: the terraces of the lines and the slopes between them, the
        // points, the hills over the caverns, and the gaps round what is flown to. A
        // point nothing comes to makes none, or it would be a pit no one leaves; a
        // brow does all the same, being the roof of a hall, and stands over the land
        // beside it.
        let flies = |i: usize| flown.iter().any(|stand| stand.point == i);
        let steps: Vec<Vec<Terrace>> = lines.iter().map(|line| stepped(line)).collect();
        let joined = |risen: &[usize], ledges: &[Point]| {
            let stand = points.iter().enumerate().filter(|(i, _)| on.contains(i) || brow(*i) || risen.contains(i)).map(|(i, p)| {
                let site = Site { walled: flies(i), ..Site::at(spot(p)) };
                Run { tree: !flies(i), ..Run::between(site, site) }
            });
            shore().chain(stand).chain(steps.iter().flat_map(|steps| runs(steps, seed))).chain(stairs.iter().flat_map(|(_, stair)| stair.iter().flat_map(|step| step.path.windows(2).map(|leg| Run::level(leg[0], leg[1], step.z))))).chain(ledges.iter().map(alone)).chain(hill()).collect::<Vec<Run>>()
        };
        let left: Vec<usize> = (0..points.len()).filter(|i| !on.contains(i)).collect();
        let mut ground = Ground::of(joined(&[], &[]), WIDEST);
        // One that stands over the land that lies there without it makes ground: the
        // nearest of that land lies lower beside it, so it is no pit.
        let (mut risen, mut left): (Vec<usize>, Vec<usize>) = left.into_iter().partition(|&i| stairs.iter().any(|(j, _)| *j == i) || spare(i) && points[i].z - ground.at(points[i].x, points[i].y) > HIGH_WALL);
        if !risen.is_empty() {
            ground = Ground::of(joined(&risen, &[]), WIDEST);
        }
        // A mouth no way comes to may lie under the land: its tunnel runs on until it
        // comes out.
        let first = cloud.points.len() + brows.len();
        let mut mouths = mouths;
        let landings: Vec<Point> = rooms.iter().map(|(_, chamber)| chamber.landing).collect();
        let overs: Vec<f64> = rooms.iter().map(|(_, chamber)| chamber.over()).collect();
        let mut ledges: Vec<(usize, Point)> = Vec::new();
        for k in (0..mouths.len()).filter(|k| !on.contains(&(first + k))) {
            let (c, mouth) = mouths[k];
            if ground.at(points[first + k].x, points[first + k].y) - mouth.z <= JUMP as f64 {
                continue;
            }
            let bores: Vec<Vec<At>> = mouths.iter().enumerate().filter(|(j, _)| *j != k).map(|(_, (c, mouth))| vec![spot(mouth), spot(&rooms[*c].1.landing)]).collect();
            let free = |(x, y): (f64, f64), ledge: bool| {
                let off = |p: &Point| (p.x - x).span(p.y - y);
                let there = strayed((x, y), seed);
                cloud.inside((x, y)) >= INLAND
                    && open[..cloud.points.len()].iter().all(|p| off(p) >= p.wide * EDGE[1] + DOOR + SHOULDER)
                    && rooms.iter().all(|(_, other)| off(&other.landing) >= other.wide + MOUTH[0] - 1.0)
                    && mouths.iter().enumerate().all(|(j, (_, other))| j == k || off(other) >= 3.0 * DOOR)
                    && clear(&[(x, y, mouth.z), spot(&rooms[c].1.landing)], &bores, &landings, &overs, &halls)
                    && (!ledge || lines.iter().chain(benches.iter().map(|(_, line)| line)).flat_map(|line| line.windows(2)).all(|leg| off_leg(there, flat(leg[0]), flat(leg[1])).0 >= CORE + ROAD))
            };
            let land = |place: (f64, f64)| {
                let (x, y) = strayed(place, seed);
                ground.at(x, y)
            };
            if let Some((out, ledge)) = outlet(&rooms[c].1, land, free) {
                mouths[k].1 = out;
                if ledge {
                    ledges.push((first + k, out));
                }
            }
        }
        let ledged: Vec<Point> = ledges.iter().map(|(_, ledge)| placed(ledge)).collect();
        if !ledged.is_empty() {
            ground = Ground::of(joined(&risen, &ledged), WIDEST);
        }
        if !flown.is_empty() {
            let gaps: Vec<Run> = flown.iter().flat_map(|stand| stand.gap(&points[stand.point], &ground)).collect();
            ground = Ground::of(joined(&risen, &ledged).into_iter().chain(gaps).collect(), WIDEST);
        }

        left.retain(|i| ledges.iter().all(|(j, _)| i != j));
        risen.extend(ledges.iter().map(|(i, _)| *i));
        let open: Vec<Point> = open[..first].iter().chain(mouths.iter().map(|(_, mouth)| mouth)).copied().collect();

        // What is flown to stands alone on the finished ground, and a
        // flight comes to it there from the nearest point that has one.
        let mut flights = Vec::new();
        for i in flown.iter().map(|stand| stand.point) {
            let p = &points[i];
            let from = points.iter().filter(|other| other.z > p.z + OVER).filter_map(|other| ground.launch(spot(p), (other.x, other.y)));
            match from.min_by(|a, b| a.2.total_cmp(&b.2)).filter(|_| ground.alone(p)) {
                Some((x, y, z)) => {
                    let (x, y) = unstrayed((x, y), seed);
                    flights.push((i, (x, y, z)));
                }
                None => settled.walked.push(i),
            }
        }
        if flights.len() < flown.len() {
            return None;
        }

        // The tunnels, in at each mouth and on to the landings of its hall, bored
        // through the finished land and nowhere out of it.
        let buried = |&(x, y, z): &At| {
            let (px, py) = strayed((x, y), seed);
            halls.iter().any(|hall| hall.over((x, y)).is_some_and(|over| z < over)) || ground.at(px, py) - z > APART
        };
        let (tunnels, dropped) = tunnels(&mouths, &rooms, &halls, kept, buried);
        let shut: Vec<usize> = dropped.iter().copied().filter(|c| !settled.shut.contains(c)).collect();
        if !shut.is_empty() {
            settled.shut.extend(shut);
            return None;
        }
        let tunnels: Vec<Vec<At>> = tunnels.iter().map(|tunnel| strides(tunnel)).collect();
        let legs: Vec<[Site; 2]> = tunnels.iter().flat_map(|way| way.windows(2)).map(|leg| [leg[0], leg[1]].map(Site::at)).collect();
        let dropped: Vec<Point> = dropped.into_iter().map(|c| rooms[c].1.landing).collect();
        let halls = halls.into_iter().map(|hall| hall.floored(&tunnels, &legs, &dropped, seed)).collect();
        let lie = |&(x, y, z): &At| {
            let (x, y) = unstrayed((x, y), seed);
            (x, y, z)
        };
        let ways = tunnels.into_iter().chain(steps.iter().map(|steps| strides(&told(steps)).iter().map(lie).collect())).collect();
        let open = Stretch::of(open, ground, &[]);
        Some((Island { centre, cell, seed, cloud, open, halls, ways, left, risen, flights, thrown: Vec::new(), bouncers: Vec::new(), bare: HashSet::new(), burrows: bucketed(legs), grown: HashMap::new(), water: HashMap::new(), fords: HashMap::new(), woods: OnceLock::new() }, thrown, through))
    }

    /// Whether a lake lies over a point, deeper than is waded: no line goes on
    /// from there.
    fn under_water(&self, i: usize) -> bool {
        let p = &self.points()[i];
        let (q, r) = self.cloud.tile_at(p.x, p.y);
        let place = (q, r, 0);
        self.water.contains_key(&place) && {
            let bed = self.wet(place, self.dry(q, r).top);
            bed.water.is_some_and(|(level, ..)| level - bed.level > 1)
        }
    }

    /// The points flown to that water stands high enough round to be swum
    /// to the top of: a lake that filled the gap.
    fn drowned(&self) -> Vec<usize> {
        let high = |p: &Point| {
            self.water.iter().any(|(&(q, r, _), over)| {
                let (x, y) = self.local(q, r);
                over.level as f64 > p.z - WALL && (x - p.x).span(y - p.y) <= gap(p)
            })
        };
        self.flights.iter().map(|&(i, _)| i).filter(|&i| high(&self.points()[i])).collect()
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
        self.flat_by(on, place, || self.by(on, place))
    }

    /// The same, `by` the plateaus there where a flat may lie.
    fn flat_by(&self, on: &Stretch, (x, y): (f64, f64), by: impl FnOnce() -> Vec<Stood>) -> Option<f64> {
        let (far, k, p) = on.points.iter().enumerate().map(|(k, p)| ((p.x - x).span(p.y - y), k, p)).min_by(|a, b| a.0.total_cmp(&b.0))?;
        // Its edge wanders in and out of its width by which way from the
        // point it lies, and never by how far: a piece of a flat apart
        // from it is a hole in the ground it lies in.
        let out = p.wide / far.max(1e-9);
        let wander = simplex_2d((p.x + (x - p.x) * out) / 9.0, (p.y + (y - p.y) * out) / 9.0, self.seed ^ noise::EDGE);
        let edge = (EDGE[0] + EDGE[1]) / 2.0 + (EDGE[1] - EDGE[0]) / 2.0 * wander;
        let cut = || on.banks[k].iter().any(|&[a, b]| crossing((p.x, p.y), (x, y), (a.x, a.y), (b.x, b.y)).is_some_and(|(_, t)| banked(p, a.z + (b.z - a.z) * t)));
        (far <= p.wide * edge && !cut() && (lain(&by()) - p.z).abs() < 0.05).then_some(p.z)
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
        if !self.open.ground.inland(place.0, place.1) {
            let surface = self.open.ground.at(place.0, place.1) + roll;
            if surface < 0.5 {
                return Err(surface);
            }
        }
        let by = self.by(&self.open, place);
        let walked = off_line(&by) <= ROAD;
        if let Some(height) = self.flat_by(&self.open, place, || by.clone()) {
            return Ok(Land { height, walked, slabs: Vec::new() });
        }
        let (treads, jut) = (self.treads(place, roll).by_line(&by), self.jut(place, &by));
        let mut land = treads.stands(&by, 0.0).max(High { stands: 1.0, plain: 1.0 });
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
    /// a brow is not asked. None where the plateau there is the sea's floor.
    fn brow(&self, place: (f64, f64)) -> Option<f64> {
        let by = self.by(&self.open, place);
        by.first().filter(|own| own.z >= 0.5)?;
        Some(self.flat_by(&self.open, place, || by.clone()).unwrap_or_else(|| terraced(&by, &self.treads(place, self.roll(place)).by_line(&by), self.jut(place, &by).max(0.0))))
    }

    /// The height of the floor of a hall at a place: the
    /// land by the open ground's own rule, with no brow under the rock.
    fn floor(&self, on: &Stretch, place: (f64, f64)) -> f64 {
        let by = self.by(on, place);
        self.flat_by(on, place, || by.clone()).unwrap_or_else(|| terraced(&by, &self.treads(place, self.roll(place)).by_line(&by), 0.0))
    }

    /// The plateaus of a stretch by a place, as the plan has it ([`strayed`]).
    fn by(&self, on: &Stretch, place: (f64, f64)) -> Vec<Stood> {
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
        jut.min(off / 2.0).min((off_line(by) - PASS[1]) / 2.0)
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
        // The sea lies over the ground where that is read unstrayed.
        if !self.open.ground.inland(x, y) {
            let by = self.open.ground.by(x, y);
            if lain(&by) < -DEPTH / 2.0 {
                return true;
            }
            if by.iter().any(|stood| stood.far < by[0].far + 2.0 * OPENED && self.open.ground.runs[stood.run as usize].to.z < 0.0) {
                return false;
            }
        }
        let flats = || self.points().iter().map(|p| ((p.x - x).span(p.y - y), p.wide)).all(|(far, wide)| far + OPENED < wide * EDGE[0] || far - OPENED > wide * EDGE[1]);
        let halls = || self.halls.iter().flat_map(|hall| &hall.chambers).all(|chamber| chamber.within((x, y)) < -FRAYED - BLENT - OPENED);
        let tunnels = || self.burrows.values().flatten().all(|[a, b]| off_leg((x, y), (a.x, a.y), (b.x, b.y)).0 > ROAD + OPENED);
        if !flats() || !halls() || !tunnels() {
            return false;
        }
        let by = self.by(&self.open, (x, y));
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

    /// For each of the `points` whose way was taken up again, the bouncer that
    /// throws up there in its place, from ground a way comes to, or the throw
    /// to another of them: at the wall nearest the point of those a throw is
    /// laid at. And those that have none, or whose ground another way crosses,
    /// which stands only as high as that way leaves it.
    fn thrown_up(&self, points: Vec<usize>, walks: &mut Walks, read: &mut Read) -> (Vec<(usize, Bouncer)>, Vec<usize>) {
        let (mut left, mut missed): (Vec<(usize, Vec<usize>)>, Vec<usize>) = (Vec::new(), Vec::new());
        for i in points {
            match walks.about(self, &self.points()[i]) {
                Some(ground) => left.push((i, ground)),
                None => missed.push(i),
            }
        }
        let mut made = Vec::new();
        while let Some((k, (bouncer, foot, top))) = left.iter().enumerate().find_map(|(k, (_, ground))| {
            let walls = ground.iter().flat_map(|&top| walks.feet(top).map(move |foot| (foot, top))).filter(|&(foot, _)| walks.common[foot]);
            Some((k, walls.take(TRIED).find_map(|(foot, top)| Some((self.throw(walks, foot, top, read)?, foot, top)))?))
        }) {
            let (i, ground) = left.remove(k);
            ground.into_iter().for_each(|place| walks.common[place] = true);
            walks.joined[top].push((foot, PACE as u32));
            made.push((i, bouncer));
        }
        missed.extend(left.into_iter().map(|(i, _)| i));
        (made, missed)
    }

    /// The bouncers of the island beside those in a way's place: from the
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
        let across: Vec<((i32, i32), Option<i32>)> = (-ACROSS..=far + ACROSS).map(on).map(|tile| (tile, read.level(ground.on, tile))).collect();
        // The ground of each, and never a bench between.
        let of = |level: Option<i32>, height: f64| level.filter(|&level| (level as f64 - height).abs() <= ITS);
        (1..=THROWN as usize).flat_map(|far| (0..across.len() - far).rev().map(move |k| (k, k + far))).find_map(|(k, on)| {
            let ((tile, level), (onto, lands)) = (across[k], across[on]);
            let (level, lands) = (of(level, low)?, of(lands, high)?);
            let levels = lands - level + OVERSHOT;
            if levels <= OVERSHOT + JUMP as i32 || levels > self.cloud.bounds.high.min(throw::MOST) as i32 || apart(tile, onto) > THROWN {
                return None;
            }
            let bouncer = Bouncer { tile, level, onto, levels: levels as u8 };
            let flat = self.flat(of_hall.map_or(&self.open, |hall| &hall.floor), self.local(tile.0, tile.1));
            let open = flat.is_none() && read.look(ground.on, tile).is_some_and(|footed| !footed.road) && near(tile, 1).all(|beside| read.level(ground.on, beside) == Some(level));
            let bare = |(q, r): (i32, i32)| of_hall.is_some() || self.stones(q, r).is_empty();
            (open && self.carries(&bouncer, ground.on, read) && near(tile, 1).chain(self.over(&bouncer)).all(bare)).then_some(bouncer)
        })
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
        } else if self.at(q, r).top.level >= HIGH {
            Habitat::Rock
        } else if peaks.any(|p| (p.x - x).span(p.y - y) <= RANGE) {
            Habitat::Range
        } else {
            Habitat::Open
        }
    }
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
        let mut height = |on: On, tile: (i32, i32)| match on {
            On::Open => island.brow(island.local(tile.0, tile.1)),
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
        // Where a hall is open at a side one walks out of it there, or in.
        let open = walks.places.len().min(walks.grounds[0].count());
        for place in (open..walks.places.len()).filter(|&place| walks.places[place].is_some()).collect::<Vec<_>>() {
            let (tile, on) = (walks.tile(place), walks.ground(place).on);
            for k in 0..6 {
                let beside = (tile.0 + PACE * DIRECTIONS[k].0, tile.1 + PACE * DIRECTIONS[k].1);
                let Some(side) = walks.grounds[0].at(beside).filter(|&side| walks.places[side].is_some()) else { continue };
                if read.goes(on, tile, k, On::Open) {
                    walks.joined[side].push((place, PACE as u32));
                }
                if read.goes(On::Open, beside, (k + 3) % 6, on) {
                    walks.joined[place].push((side, PACE as u32));
                }
            }
        }
        // The ways, a place to every few tiles of them, one to all that part from one
        // another there. One steps off a way wherever the land beside it lies near
        // its height.
        let mut nodes: HashMap<(u64, u64), usize> = HashMap::new();
        for way in &island.ways {
            let mut last: Option<(usize, At)> = None;
            let legs = way.windows(2).flat_map(|leg| {
                let ((ax, ay, az), (bx, by, bz)) = (leg[0], leg[1]);
                let steps = ((bx - ax).span(by - ay) / PACE as f64).ceil().max(1.0) as i32;
                (1..steps).map(move |k| k as f64 / steps as f64).map(move |on| (ax + (bx - ax) * on, ay + (by - ay) * on, az + (bz - az) * on)).chain([leg[1]])
            });
            for (x, y, z) in way.first().copied().into_iter().chain(legs) {
                let node = *nodes.entry((x.to_bits(), y.to_bits())).or_insert_with(|| {
                    let tile = island.cloud.tile_at(x, y);
                    let node = walks.joined.len();
                    walks.strides.push(tile);
                    walks.joined.push(Vec::new());
                    for ground in 0..walks.grounds.len() {
                        // In a hall a ledge may stand by a way, and few places tell it.
                        let near = if ground == 0 { SHOULDER + 1.0 } else { ITS };
                        for place in walks.about_tile(ground, tile, (ROAD + SHOULDER).ceil() as i32) {
                            if (walks.height(place) - z).abs() <= near {
                                let far = apart(walks.tile(place), tile).max(1) as u32;
                                walks.joined[node].push((place, far));
                                walks.joined[place].push((node, far));
                            }
                        }
                    }
                    node
                });
                if let Some((before, at)) = last {
                    let far = (at.0 - x).span(at.1 - y).ceil() as u32;
                    walks.joined[node].push((before, far));
                    walks.joined[before].push((node, far));
                }
                last = Some((node, (x, y, z)));
            }
        }
        let strides = walks.places.len()..walks.joined.len();
        walks.settled = vec![0; strides.end];
        walks.common = vec![false; strides.end];
        for node in walks.spread(strides) {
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
        let walls = (0..6).filter(move |&k| self.places[top].is_some() && self.from[top] >> k & 1 == 0);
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
            let mut sides: Vec<usize> = self.joined[node].iter().map(|&(side, _)| side).collect();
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

    /// The ground about a point, its nearest places first: none where a way
    /// comes to it.
    fn about(&self, island: &Island, p: &Point) -> Option<Vec<usize>> {
        let middle = island.cloud.tile_at(p.x, p.y);
        let start = self.about_tile(0, middle, 2 * PACE).into_iter().find(|&place| (self.height(place) - p.z).abs() <= ITS)?;
        let ground = self.spread(std::iter::once(start));
        ground.iter().all(|&node| !self.common[node]).then_some(ground)
    }

    /// Whether a way or a throw comes to a point of the open ground.
    fn comes(&self, island: &Island, p: &Point) -> bool {
        let middle = island.cloud.tile_at(p.x, p.y);
        self.about_tile(0, middle, 2 * PACE).into_iter().any(|place| (self.height(place) - p.z).abs() <= ITS && self.common[place])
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

/// The line of a way from `a` to `b`, each a place and a height, no
/// steeper than `grade`: straight where they stand far enough apart for
/// their heights, else in legs that swing to either side of the line
/// between them by turns, as far as makes the way long enough. A turn
/// stands no further out than `kept` lets it, and there is none where that
/// leaves no way long enough. Each `shape` under
/// [`SHAPES`] is another such way: swung first to the other side, or in
/// more legs.
fn climb(a: At, b: At, shape: usize, grade: f64, kept: impl Fn((f64, f64)) -> (f64, f64)) -> Option<Vec<At>> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let far = dx.span(dy).max(1e-9);
    let need = SLACK * (b.2 - a.2).abs() / grade;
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
    if grade * whole < (b.2 - a.2).abs() {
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
/// `left` about or right, as far as makes it long enough for its climb, and in to
/// it from there. None where it need not, or would go all the way round.
fn rounded(a: At, b: At, left: bool, radius: f64, grade: f64, kept: impl Fn((f64, f64)) -> (f64, f64)) -> Option<Vec<At>> {
    let (low, high) = if a.2 <= b.2 { (a, b) } else { (b, a) };
    let (dx, dy) = (low.0 - high.0, low.1 - high.1);
    let far = dx.span(dy);
    let turn = (SLACK * (high.2 - low.2) / grade - far) / radius;
    if far < 1.3 * radius || turn <= 0.0 || turn > 1.7 * PI {
        return None;
    }
    let toward = dy.angle(dx);
    let legs = (turn / (PI / 7.0)).ceil().max(2.0) as usize;
    let sweep = if left { turn.max(PI / 5.0) } else { -turn.max(PI / 5.0) };
    let round = (0..=legs).map(|k| toward + sweep * k as f64 / legs as f64).map(|at| kept((high.0 + radius * at.cosine(), high.1 + radius * at.sine())));
    let places: Vec<(f64, f64)> = std::iter::once(flat(low)).chain(round).chain([flat(high)]).collect();
    let whole = long(&places);
    if grade * whole < high.2 - low.2 {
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

/// Whether a `line` of the tree lies clear of those `laid` and of every one of
/// `points` it does not end at: no two cross, whatever their heights, and none
/// comes nearer another than `room` but where the one leaves the other or their
/// points stand nearer, or the ground of one would cut the other's.
fn aside(line: &[At], laid: &[Vec<At>], points: &[Point], room: f64) -> bool {
    let pointed = |end: (f64, f64)| points.iter().any(|p| (p.x, p.y) == end);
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
        let ends = |leg: [(f64, f64); 2]| leg.into_iter().filter(|&end| pointed(end));
        let between = ends([a, b]).flat_map(|e| ends([c, d]).map(move |f| (e.0 - f.0).span(e.1 - f.1))).fold(f64::INFINITY, f64::min);
        legs_apart(a, b, c, d) > room.min(0.8 * between)
    };
    let ends = [flat(line[0]), flat(line[line.len() - 1])];
    let keep = |p: &Point| ends.iter().map(|end| 0.7 * (end.0 - p.x).span(end.1 - p.y)).fold((0.8 * p.wide).max(CORE + ROAD).min(room + 2.0), f64::min);
    let off = |p: &Point| line.windows(2).all(|leg| off_leg((p.x, p.y), flat(leg[0]), flat(leg[1])).0 > keep(p));
    points.iter().filter(|p| !ends.contains(&(p.x, p.y))).all(off)
        && line.windows(2).enumerate().all(|(k, leg)| line.windows(2).skip(k + 1).all(|other| apart(leg, other)))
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

/// The leg of a hill, but for where it runs over the level ground of one of `points`:
/// there both would be the ground of one place. Where it ends it stands all the same, or
/// what it is held over there would have no roof.
fn broken([a, b]: [(f64, f64); 2], points: &[Point]) -> Vec<[(f64, f64); 2]> {
    let far = (b.0 - a.0).span(b.1 - a.1);
    let on = |along: f64| (a.0 + (b.0 - a.0) * along, a.1 + (b.1 - a.1) * along);
    let mut over: Vec<(f64, f64)> = points.iter().filter_map(|p| {
        let (off, along) = off_leg((p.x, p.y), a, b);
        let half = p.wide * EDGE[1] + SHOULDER;
        (off < half && far > 0.0).then(|| (half * half - off * off).sqrt() / far).map(|half| (along - half, along + half))
    }).collect();
    over.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut legs, mut from) = (Vec::new(), 0.0);
    for (begins, ends) in over {
        if begins > from {
            legs.push([on(from), on(begins.min(1.0))]);
        }
        from = f64::max(from, ends);
    }
    legs.push(if from < 1.0 { [if from > 0.0 { on(from) } else { a }, b] } else { [b, b] });
    legs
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
/// to walk between, and as level at its ends as `flats` ask where its climb leaves
/// the room.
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

/// The benches of a line that is climbed by so many `throws`: the first at the height
/// it leaves from, half as long as the others, as the last is, on the point's own.
fn stair(line: &[At], throws: usize) -> Vec<Terrace> {
    let places: Vec<(f64, f64)> = line.iter().copied().map(flat).collect();
    let (from, to) = (line[0].2, line[line.len() - 1].2);
    let apart = long(&places) / throws as f64;
    let gap = CLIFF.min(apart / 2.0);
    (0..=throws).map(|k| {
        let at = |end: f64| k as f64 * apart + end * (apart - gap) / 2.0;
        let path = part(&places, at(-1.0).max(0.0), if k == throws { f64::INFINITY } else { at(1.0) });
        Terrace { z: if k == throws { to } else { from + (to - from) * k as f64 / throws as f64 }, path, slope: Vec::new() }
    }).collect()
}

/// The ground of a line's terraces and of the slopes between them.
fn runs(steps: &[Terrace], seed: u64) -> Vec<Run> {
    let mut runs = Vec::new();
    for (k, step) in steps.iter().enumerate() {
        runs.extend(step.path.windows(2).map(|leg| Run::level(leg[0], leg[1], step.z)));
        let Some(next) = steps.get(k + 1) else { break };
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

/// The mouths of the halls whose chambers are `rooms`, each by the hall it is of:
/// the chamber each opens into, and the point of the open ground it is, at the
/// height of the landing there and clear of the hall's wall, so the hill stands up
/// between the two. A hall has one, one of more chambers than two a second well off
/// from it, and every chamber `shut` its own. It is where the `land` the points
/// alone make lies nearest that height, and none where there is no room for one.
fn mouths(cloud: &Cloud, rooms: &[(usize, Chamber)], shut: &[usize], land: impl Fn((f64, f64)) -> f64) -> Vec<(usize, Point)> {
    let mut mouths: Vec<(usize, Point)> = Vec::new();
    let best = |chambers: &[usize], taken: &[(usize, Point)], apart: f64| {
        let places = chambers.iter().flat_map(|&c| MOUTH.iter().flat_map(move |&out| (0..COMPASS / 5).map(move |k| (c, out, bearing(k, COMPASS / 5)))));
        let stands = places.filter_map(|(c, out, (ux, uy))| {
            let Chamber { landing, wide, .. } = rooms[c].1;
            let (x, y) = (landing.x + ux * (wide + out), landing.y + uy * (wide + out));
            let off = |p: &Point| (p.x - x).span(p.y - y);
            let free = cloud.inside((x, y)) >= INLAND
                && cloud.points.iter().all(|p| off(p) >= p.wide * EDGE[1] + DOOR + SHOULDER)
                && rooms.iter().all(|(_, other)| off(&other.landing) >= other.wide + MOUTH[0] - 1.0)
                && taken.iter().all(|(_, other)| off(other) >= apart);
            free.then(|| ((land((x, y)) - landing.z).abs() + out, c, Point { x, y, wide: DOOR, ..landing }))
        });
        stands.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, c, mouth)| (c, mouth))
    };
    for hall in 0..rooms.last().map_or(0, |(hall, _)| hall + 1) {
        let chambers: Vec<usize> = (0..rooms.len()).filter(|&c| rooms[c].0 == hall).collect();
        let first = best(&chambers, &mouths, 3.0 * DOOR);
        mouths.extend(first);
        let others: Vec<usize> = chambers.iter().copied().filter(|&c| first.is_some_and(|(own, _)| own != c)).collect();
        if others.len() > 1 {
            mouths.extend(best(&others, &mouths, SECOND));
        }
    }
    for &c in shut {
        mouths.extend(best(&[c], &mouths, 3.0 * DOOR));
    }
    mouths
}

/// Where the tunnel out of a chamber comes out of the `land` if its mouth lies under
/// that, the nearest of all ways round that is `free`, and whether it is a ledge on a
/// cliff: else the land lies there as high as its floor.
fn outlet(chamber: &Chamber, land: impl Fn((f64, f64)) -> f64, free: impl Fn((f64, f64), bool) -> bool) -> Option<(Point, bool)> {
    let (landing, from) = (chamber.landing, chamber.wide + MOUTH[0]);
    let outs = (0..COMPASS / 5).map(|k| bearing(k, COMPASS / 5)).filter_map(|(ux, uy)| {
        let on = |out: f64| (landing.x + ux * out, landing.y + uy * out);
        let over = |out: f64| land(on(out)) - landing.z;
        let out = (0..=BORED).map(|k| from + k as f64).find(|&out| over(out) <= JUMP as f64)? + DOOR;
        let ledge = over(out) < -HIGH_WALL;
        ((ledge || over(out).abs() <= 1.0) && free(on(out), ledge)).then(|| (out, Point { x: on(out).0, y: on(out).1, wide: DOOR, ..landing }, ledge))
    });
    outs.min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, mouth, ledge)| (mouth, ledge))
}

/// The tunnels in at the `mouths` and on from there to every landing of `rooms`
/// one comes to, each `buried` all the way or in a hall, and the chambers none
/// does. One is straight, or in legs, or wound inside the rock, and runs clear of
/// those before it.
fn tunnels(mouths: &[(usize, Point)], rooms: &[(usize, Chamber)], halls: &[Hall], kept: impl Fn((f64, f64)) -> (f64, f64) + Copy, buried: impl Fn(&At) -> bool) -> (Vec<Vec<At>>, Vec<usize>) {
    let landings: Vec<Point> = rooms.iter().map(|(_, chamber)| chamber.landing).collect();
    let over: Vec<f64> = rooms.iter().map(|(_, chamber)| chamber.over()).collect();
    let spot = |p: &Point| (p.x, p.y, p.z);
    let (mut laid, mut on) = (Vec::<Vec<At>>::new(), Vec::new());
    for (c, mouth) in mouths {
        let way = vec![spot(mouth), spot(&landings[*c])];
        if clear(&way, &laid, &landings, &over, halls) {
            laid.push(way);
            on.push(*c);
        }
    }
    let mut joints: Vec<At> = Vec::new();
    loop {
        let asks = |a: At, b: At| (a.0 - b.0).span(a.1 - b.1).max((a.2 - b.2).abs() / GRADE);
        let mut joins: Vec<(f64, usize, At, At)> = Vec::new();
        for c in (0..rooms.len()).filter(|c| !on.contains(c)) {
            let to = spot(&landings[c]);
            joins.extend(on.iter().map(|&j| spot(&landings[j])).chain(joints.iter().copied()).map(|from| (asks(from, to), c, from, to)));
        }
        joins.sort_by(|a, b| a.0.total_cmp(&b.0));
        let found = joins.into_iter().find_map(|(_, c, a, b)| {
            let shapes = (0..SHAPES).filter_map(|shape| climb(a, b, shape, GRADE, kept)).chain([true, false].map(|left| wound(a, b, left, kept))).chain((0..SHAPES).filter_map(|shape| climb(a, b, shape, STEEP, kept)));
            let runs = |way: &Vec<At>| STEEP * long(&way.iter().copied().map(flat).collect::<Vec<_>>()) >= (b.2 - a.2).abs() && clear(way, &laid, &landings, &over, halls) && strides(way).iter().all(&buried);
            shapes.into_iter().find(runs).map(|way| (c, way))
        });
        let Some((c, way)) = found else { break };
        on.push(c);
        let places = strides(&way);
        joints.extend(&places[1..places.len() - 1]);
        laid.push(way);
    }
    (laid, (0..rooms.len()).filter(|c| !on.contains(c)).collect())
}

/// Where a place lies in the plan the ground is read by: the outline of every
/// plateau strays in it, and the ground is read whole at the place strayed to.
fn strayed((x, y): (f64, f64), seed: u64) -> (f64, f64) {
    let stray = |k: u64| STRAY * simplex_2d(x / WANDERS, y / WANDERS, seed ^ k);
    (x + stray(noise::STRAY[0]), y + stray(noise::STRAY[1]))
}

/// The place that lies at `at` in that plan: it strays less than it goes, so
/// stepping back by what is left over comes to it.
fn unstrayed(at: (f64, f64), seed: u64) -> (f64, f64) {
    (0..40).fold(at, |place, _| {
        let (x, y) = strayed(place, seed);
        (place.0 + 0.7 * (at.0 - x), place.1 + 0.7 * (at.1 - y))
    })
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

/// Whether `way` runs clear of every way of `laid`, every one of `halls` it
/// has no end in and every one of
/// `points` but those at its ends: no leg of it within two ways' width of
/// a leg it shares no end with, another way's or its own, none leaving a
/// place close beside another way's leg from there or along it, and none
/// over the middle of a point's flat but the leg that ends there, but where the one passes
/// well over the other ([`APART`]), or over what stands in a hall as high as
/// `over` says for each point. Two points stand as near as
/// they were drawn: a way to one comes no nearer another, or a way to
/// another, than the two points are.
fn clear(way: &[(f64, f64, f64)], laid: &[Vec<(f64, f64, f64)>], points: &[Point], over: &[f64], halls: &[Hall]) -> bool {
    let room = 2.0 * ROAD + 1.0;
    let beside = |p: (f64, f64), leg: &[(f64, f64, f64)]| beside_leg(p, leg[0], leg[1]);
    let parted = |at: (f64, f64), a: f64, b: f64| halls.iter().any(|hall| hall.parts(at, a.min(b), a.max(b)));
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
        // Legs to two points keep the room the points leave them, but for one
        // in a hall and one on the land over it: those keep the whole room
        // until its roof is between them.
        let pointed = |end: &(f64, f64)| points.iter().any(|p| (p.x, p.y) == *end);
        let roofed = |e: &At, f: &At| parted(flat(*e), e.2, f.2) || parted(flat(*f), e.2, f.2);
        let between = one.iter().filter(|e| pointed(&flat(**e))).flat_map(|e| other.iter().filter(|f| pointed(&flat(**f)) && !roofed(e, f)).map(|f| (e.0 - f.0).span(e.1 - f.1))).fold(f64::INFINITY, f64::min);
        let room = room.min(0.9 * between);
        // Where two legs cross, one passes over the other or they meet.
        if let Some((t, u)) = crossing(a, b, c, d) {
            return ((one[0].2 + (one[1].2 - one[0].2) * t) - (other[0].2 + (other[1].2 - other[0].2) * u)).abs() >= APART;
        }
        // Else they come nearest at an end of one: each end keeps its
        // room from the other leg, or stands right over or under it. Two
        // ways side by side nearer than their room are in each other's
        // width whatever their heights, but where one runs in a hall and
        // the other over its roof.
        let ends = [(one[0], other), (one[1], other), (other[0], one), (other[1], one)];
        ends.iter().all(|&(end, leg)| {
            let (far, height) = beside(flat(end), leg);
            far > room || (height - end.2).abs() >= APART && (far <= STACK || parted(flat(end), height, end.2))
        })
    };
    let own = || way.windows(2).enumerate().all(|(k, leg)| way.windows(2).skip(k + 1).all(|other| apart(leg, other)));
    let ends = [way.first(), way.last()].map(|end| end.map(|&p| flat(p)));
    // A point at an end of the way is come to by one leg, and the rest
    // keep off its middle as they do off any other's.
    let keep = |p: &Point| ends.iter().flatten().map(|end| (end.0 - p.x).span(end.1 - p.y)).filter(|far| *far > 0.0).map(|far| 0.9 * far).fold(CORE + ROAD, f64::min);
    // A way keeps off a point's flat, or passes well under it, or over the
    // rock over it.
    let flats = || points.iter().zip(over).all(|(p, &over)| {
        way.windows(2).filter(|leg| leg.iter().all(|&end| flat(end) != (p.x, p.y))).all(|leg| {
            let (far, height) = beside((p.x, p.y), leg);
            far > keep(p) || p.z - height >= APART || height >= over
        })
    });
    let rooms = || halls.iter().all(|hall| hall.clear(way));
    let free = || way.windows(2).all(|leg| laid.iter().flat_map(|other| other.windows(2)).all(|other| apart(leg, other)));
    rooms() && flats() && own() && free()
}

/// The heights at which the leg from `a` to `b` comes within `reach` of a
/// place and leaves it again, none where it does not come so near.
fn within(p: (f64, f64), reach: f64, a: At, b: At) -> Option<[f64; 2]> {
    let (far, along) = off_leg(p, flat(a), flat(b));
    let long = (b.0 - a.0).span(b.1 - a.1).max(1e-9);
    (far <= reach).then(|| {
        let half = reach / long;
        [(along - half).max(0.0), (along + half).min(1.0)].map(|at| a.2 + (b.2 - a.2) * at)
    })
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

    /// Every point of an island's open ground but those flown to or thrown up to
    /// is walked to from the sea, the highest peak as the lowest landing, and
    /// every point stands at its height. One no way has the room to come to is come to
    /// by its bouncers, or through the hall it is a mouth of.
    #[test]
    fn every_point_not_flown_to_is_walked_to() {
        let (mut points, mut left, mut risen) = (0, 0, 0);
        for island in islands() {
            let thrown = OnceCell::new();
            let thrown = || thrown.get_or_init(|| walked(|q, r| island.at(q, r), ashore(&island), JUMP as i32, &island.bouncers));
            let walked = walked(|q, r| island.at(q, r), ashore(&island), 1, &[]);
            for (i, p) in island.points().iter().enumerate() {
                if island.left.contains(&i) {
                    left += 1;
                    continue;
                }
                points += 1;
                let (q, r) = island.cloud.tile_at(p.x, p.y);
                let stands = island.at(q, r).top;
                // Its ground, or the river that runs over it in a bed.
                assert!((stands.surface - p.z).abs().min(stands.water.map_or(f64::INFINITY, |water| (water.1 - p.z).abs())) < 1.0, "the {:?} at ({:.0}, {:.0}) on the island at {:?} stands off its height", p.kind, p.x, p.y, island.centre);
                if island.risen.contains(&i) {
                    risen += 1;
                    assert!(thrown().contains(&(q, r, stands.level)), "no throw comes up to the {:?} at ({:.0}, {:.0}, {:.0}) on the island at {:?}", p.kind, p.x, p.y, p.z, island.centre);
                    continue;
                }
                let otherwise = island.flights.iter().any(|flight| flight.0 == i) || island.thrown.iter().any(|thrown| thrown.0 == i);
                assert!(walked.contains(&(q, r, stands.level)) || otherwise, "no walk to the {:?} at ({:.0}, {:.0}, {:.0}) on the island at {:?}", p.kind, p.x, p.y, p.z, island.centre);
            }
        }
        assert!(points > 50 * left, "nothing comes to {left} points, and to {points} something does");
        assert!(risen > 0, "every point has a way or none has ground");
    }

    /// Every chamber of the cloud's caverns is a room under the rock, and its
    /// landing is walked to from the sea, at its height: on the hall's floor, or
    /// on open ground where another point's lies over that. Not so one that
    /// another stands nearer than two ways are wide, whose way may cross it.
    #[test]
    fn every_cavern_is_a_room_walked_into() {
        let (mut within, mut open) = (0, 0);
        for island in islands() {
            let walked = walked(|q, r| island.at(q, r), ashore(&island), 1, &[]);
            assert_eq!(island.halls.iter().map(|hall| hall.chambers.len()).sum::<usize>(), island.cloud.caverns.iter().map(|cavern| cavern.chambers.len()).sum::<usize>());
            for hall in &island.halls {
                let points = &hall.floor.points;
                for p in points {
                    let (q, r) = island.cloud.tile_at(p.x, p.y);
                    let crowded = points.iter().chain(island.points()).filter(|other| (other.x, other.y) != (p.x, p.y) && (other.z - p.z).abs() < SPAN).any(|other| (other.x - p.x).span(other.y - p.y) < 2.0 * ROAD + 1.0);
                    let stands = island.at(q, r).tiles().enumerate().find(|(_, floor)| (floor.spot.surface - p.z).abs() < 1.0);
                    assert!(crowded || stands.is_some_and(|(_, floor)| walked.contains(&(q, r, floor.spot.level))), "no walk to the landing at ({q}, {r}, {:.0}) in a cavern on the island at {:?}", p.z, island.centre);
                    *if stands.is_some_and(|(k, _)| k > 0) { &mut within } else { &mut open } += 1;
                }
                // Round each landing the hall is hollow and its rock whole, and
                // nothing hangs from that thinner than three tiles about a
                // corner but a slab.
                for chamber in &hall.chambers {
                    let (q, r) = island.cloud.tile_at(chamber.landing.x, chamber.landing.y);
                    let floors = near((q, r), chamber.wide as i32).filter_map(|(q, r)| {
                        let column = island.at(q, r);
                        let k = column.under.iter().position(|floor| !floor.spot.road && floor.bored)?;
                        let over = if k == 0 { column.top.level } else { column.under[k - 1].spot.level };
                        let roof = column.under[k].roof;
                        assert!(roof + THICK <= over + 1, "the rock over ({q}, {r}) is thin");
                        let round = DIRECTIONS.map(|(dq, dr)| island.at(q + dq, r + dr).rock(roof + 1));
                        assert!(roof + THICK >= over || (0..6).any(|k| round[k] && round[(k + 1) % 6]), "a post hangs at ({q}, {r}) from {over} to {roof}");
                        Some((q, r))
                    });
                    assert!(floors.count() > 40, "no room in the rock at ({q}, {r})");
                }
            }
        }
        assert!(within > 10 * open, "{within} landings in the rock and {open} not");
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

    /// What a bouncer throws up to in a way's place is come to from the sea
    /// by steps walked or jumped and those throws, each over a wall and none
    /// higher than the cloud says, however low that is. Others throw up to ground
    /// that nothing else comes to. One in a hall stands on its
    /// floor, clear of stone, and throws up to that under the roof.
    #[test]
    fn what_is_thrown_up_to_is_come_to_by_its_throws() {
        let (mut thrown, mut within, mut beyond) = (0, 0, 0);
        let lower = islands().map(|island| Island::solve(Cloud { bounds: throw::Bounds { high: 25, far: 50 }, ..island.cloud }));
        for island in islands().chain(lower) {
            assert!(island.bouncers.iter().all(|bouncer| bouncer.levels <= island.cloud.bounds.high));
            let throws: Vec<Bouncer> = island.thrown.iter().map(|&(_, bouncer)| bouncer).collect();
            let come = walked(|q, r| island.at(q, r), ashore(&island), JUMP as i32, &throws);
            for &(i, bouncer) in &island.thrown {
                thrown += 1;
                let p = &island.points()[i];
                let (q, r) = island.cloud.tile_at(p.x, p.y);
                let middle = (q, r, island.at(q, r).top.level);
                assert!(come.contains(&middle), "the {:?} at ({q}, {r}) on the island at {:?} is not come to by {bouncer:?}", p.kind, island.centre);
                let level = |(q, r): (i32, i32)| island.at(q, r).top.level;
                assert_eq!(level(bouncer.onto) - level(bouncer.tile) + OVERSHOT, bouncer.levels as i32);
                assert!(level(bouncer.onto) - level(bouncer.tile) > JUMP as i32 && island.bouncers.contains(&bouncer));
            }
            beyond += island.bouncers.iter().filter(|by| !come.contains(&(by.onto.0, by.onto.1, by.level + by.levels as i32 - OVERSHOT))).count();
            for bouncer in island.bouncers.iter().filter(|bouncer| island.at(bouncer.tile.0, bouncer.tile.1).top.level != bouncer.level) {
                within += 1;
                let floor = |(q, r): (i32, i32), level: i32| island.at(q, r).under.into_iter().find(|floor| floor.bored && floor.spot.level == level).unwrap_or_else(|| panic!("no floor at ({q}, {r}, {level}) for {bouncer:?}"));
                let (q, r) = bouncer.tile;
                assert_eq!(island.cover_under(q, r, &floor((q, r), bouncer.level)), Cover::NONE.with_bouncer(bouncer.levels));
                assert!(floor((q, r), bouncer.level).roof - bouncer.level >= bouncer.levels as i32 + HEADROOM, "{bouncer:?} throws one into the roof");
                assert!(near((q, r), 1).filter(|&side| side != (q, r)).all(|(q, r)| island.cover_under(q, r, &floor((q, r), bouncer.level)).is_empty()), "stone stands by {bouncer:?}");
                floor(bouncer.onto, bouncer.level + bouncer.levels as i32 - OVERSHOT);
            }
        }
        assert!(thrown > 0, "nothing is thrown up to");
        assert!(within > 0, "no bouncer stands in a hall");
        assert!(beyond > 0, "no bouncer throws up to what nothing else comes to");
    }

    /// What is flown to is come to by no walk nor jump from the sea, and by
    /// a flight: from a brow that is come to, down the line to the point no steeper than a glider sinks, clear of every
    /// tile until it is over the point's own plateau.
    #[test]
    fn what_is_flown_to_is_glided_to_and_never_climbed() {
        let mut flown = 0;
        for island in islands() {
            let level = |x: f64, y: f64| {
                let (q, r) = island.cloud.tile_at(x, y);
                let level = island.at(q, r).top.level;
                (q, r, level)
            };
            let [climbed, thrown] = [&[][..], &island.bouncers].map(|throws| walked(|q, r| island.at(q, r), ashore(&island), JUMP as i32, throws));
            for (p, (x, y, z)) in island.flights.iter().map(|&(i, from)| (&island.points()[i], from)) {
                flown += 1;
                assert!(!climbed.contains(&level(p.x, p.y)), "the {:?} at ({:.0}, {:.0}) on the island at {:?} is climbed to", p.kind, p.x, p.y, island.centre);
                let far = (x - p.x).span(y - p.y);
                let on = |out: f64| level(p.x + (x - p.x) * out / far, p.y + (y - p.y) * out / far);
                let brow = (0..=2 * WIDEST as i32).map(|k| on(far + k as f64)).find(|at| at.2 as f64 >= z && thrown.contains(at));
                assert!(brow.is_some(), "no one stands where the flight to ({:.0}, {:.0}) on the island at {:?} leaves from", p.x, p.y, island.centre);
                let top = p.z - WALL / 2.0;
                let over = (0..2 * far as i32).map(|k| far - k as f64 / 2.0).find(|&out| {
                    let ground = on(out).2 as f64;
                    let high = p.z + OVER + FLIGHT * out;
                    assert!(ground <= high || out > far - WIDEST, "the flight to ({:.0}, {:.0}) on the island at {:?} meets the ground {out:.0} off it", p.x, p.y, island.centre);
                    ground >= top && out < gap(p)
                });
                assert!(over.is_some(), "the flight to ({:.0}, {:.0}) on the island at {:?} comes down short", p.x, p.y, island.centre);
            }
        }
        assert!(flown > 0, "nothing is flown to");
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
        let stands = |i: &usize| !island.left.contains(i) && island.flights.iter().all(|flight| flight.0 != *i) && island.thrown.iter().all(|thrown| thrown.0 != *i);
        let low = (0..island.cloud.points.len()).filter(stands).map(|i| &island.cloud.points[i]).min_by(|a, b| a.z.total_cmp(&b.z)).expect("a point");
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
