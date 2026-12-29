//! The ways of an island, found by one search.
//!
//! [`Ways::of`] joins all that the points of a cloud came to be, the landings with open
//! ground and the chambers in the rock, so that a wagon goes from any to any. One that is not
//! joined to the rest looks outward for whatever asks the least to come to of all it is not
//! joined to, and has a way laid there: to the middle of another, or on to a way met before
//! that. What is joined to the fewest looks first, and of those the highest, until all are one.
//!
//! **A way is its ground.** Every tile as far to either side of one as it is wide is a floor
//! at its height, whatever else lies there ([`Island::lies`]), so what is planned is what is
//! walked, and a way asks nothing of how the land about it comes to stand. That land is made
//! of the way too, where nothing else has the place ([`Lie::Open`]). Under what has it the way
//! is a tunnel, and in the ground of a landing a cutting. So rock over a tunnel is a landing's
//! or another way's, and nothing laid later takes it away.
//!
//! **Three rules** hold for every leg of a way, the first and the last as any other:
//! it climbs no steeper than a wagon does where it lies on the island, whatever the plan makes
//! of its length ([`STEEP`]); it has a place with another thing, the ground of a landing, the
//! floor of a chamber, the middle of either or a way, itself too, only level with that or a
//! headroom and rock apart ([`Net::lies`]), but in the ground of the landing it leaves and of
//! the one it comes to, which it may be cut into; and all of its width is on the island.
//!
//! **Winding.** Some ground is easier going than other, in stretches ([`WAVES`]), and a way
//! keeps to that as far as it pays. So one between near places is straight and one between far
//! ones is not. It climbs open ground by terraces, a slope and then a level, and rock evenly.
//!
//! **Further ways.** Once all are one, each landing and chamber has another laid from it if there
//! is one that comes to a place in no more than a share ([`SPARED`]) of what going round by those
//! there are takes, and is easy: the search comes on it soon ([`SOON`]).

use super::*;

/// How much of the way round a further way comes to at the most.
const SPARED: f64 = 0.4;

/// How many places are looked at for a further way, and for one that is needed: past so many
/// there is none to be found in good time.
const SOON: usize = 8_000;
const LONG: usize = 1_500_000;

/// How far apart the places are that a way is judged at, in tiles: half a step of it lies
/// between two, or a little less.
const HALF: f64 = BORE / 4.0;

/// The steps on from a place, a twelfth of a turn apart, each by the half of it.
const ON: [(i32, i32); 12] = [(2, 0), (1, 1), (0, 2), (-1, 2), (-2, 2), (-2, 1), (-2, 0), (-1, -1), (0, -2), (1, -2), (2, -2), (2, -1)];
/// No way more than another, for a first step.
const ANY: u8 = 12;

/// How far under a landing's ground a way runs that is a tunnel there, and how far apart in
/// height two pass each other, in levels.
const COVER: f64 = APART + 1.0;
const PASSES: f64 = (HEADROOM + THICK) as f64;

/// How near each other two that do not pass may run, in tiles of the plan, which draws the
/// island out by as much as a third in places: each is as wide as a way.
const CLOSE: f64 = 6.0;

/// The steepest a way climbs where it lies, and all in all, in levels a tile.
const STEEP: f64 = 0.66;
const GRADED: f64 = 0.45;

/// The lowest one runs, a little under the lowest landing.
const LOW: f64 = 0.4;

/// How many times as much a tile of the hardest going asks as one of the easiest, less one, and
/// how wide its stretches are, in tiles: broad ones and the lesser in them.
const HARD: f64 = 1.6;
const WAVES: [f64; 2] = [48.0, 19.0];

/// What a tile asks on a landing's level ground, in the open all in all and in the rock, where
/// the easiest going asks one; what going into the rock or out of it does, a level up or down,
/// and a turn of so many twelfths.
const FLAT: f64 = 0.8;
const EVEN: f64 = 1.5;
const BORED: f64 = 3.0;
const MOUTH: f64 = 8.0;
const CLIMB: f64 = 0.35;
const TURNS: [f64; 3] = [0.0, 0.5, 3.0];

/// How many times the least it can be what is left to go is taken for: a way found is not the
/// one that asks the very least, and is found many times sooner.
const EAGER: f64 = 2.0;

/// The furthest a height is looked for that a way may go to, in tiles.
const SIGHT: f64 = 11.0;

/// No landing, and no step.
const NONE: u16 = u16::MAX;
const START: u32 = u32::MAX;

/// The ways of an island: each by the places it goes through where they lie on the island, the
/// runs the land is made of about those that lie open, and the legs of the rest.
pub(super) struct Ways {
    pub ways: Vec<Vec<At>>,
    pub runs: Vec<Run>,
    pub bored: Vec<[Site; 2]>,
}

impl Ways {
    /// The ways between the landings that `owns` have open ground in `claims`, and the chambers
    /// of the `halls`.
    pub fn of(cloud: &Cloud, claims: &Claims, owns: &[usize], halls: &[Hall]) -> Self {
        let mut net = Net::new(cloud, claims, owns, halls);
        net.join_all();
        net.further();
        let seed = cloud.seed;
        let lies: Vec<Vec<At>> = net.ways.iter().map(|way| way.iter().map(|&(at, ..)| {
            let (x, y) = unstrayed(flat(at), seed);
            (x, y, at.2)
        }).collect()).collect();
        let bored = net.ways.iter().zip(&lies).flat_map(|(way, lies)| (1..way.len()).filter(|&k| !open(way, k)).map(|k| [lies[k - 1], lies[k]].map(Site::at)));
        Ways { runs: net.ways.iter().flat_map(|way| runs(way, seed)).collect(), bored: bored.collect(), ways: lies }
    }
}

/// How a way lies at a place: open to the sky on ground it makes or on what stands level with
/// it, under or over another thing, or in a cutting in the ground of a landing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Lie {
    Open,
    Rock,
    Cut,
}

/// The slope a step is of: none, one from terrace to terrace in a step, or the first or the
/// second of one in two.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slope {
    None,
    Whole,
    First,
    Second,
}

/// A place of a way in the plan, how it lies there, and the slope it comes to it by.
type Trod = (At, Lie, Slope);

/// Whether the leg of a way that ends at its `k`th place lies open.
fn open(way: &[Trod], k: usize) -> bool {
    way[k - 1].1 == Lie::Open && way[k].1 == Lie::Open
}

/// The runs the land is made of about a way, where it lies open. Its own tiles are its floor's,
/// so they follow it as near as the land about needs.
fn runs(way: &[Trod], seed: u64) -> Vec<Run> {
    const NEAR: f64 = 0.8;
    let level = |k: usize| k < way.len() && open(way, k) && way[k].0 .2 == way[k - 1].0 .2;
    let mut runs = Vec::new();
    let mut k = 1;
    while k < way.len() {
        let from = k - 1;
        if !open(way, k) {
            k += 1;
        } else if level(k) {
            while level(k) {
                k += 1;
            }
            let places: Vec<(f64, f64)> = way[from..k].iter().map(|trod| flat(trod.0)).collect();
            runs.extend(thinned(&places, NEAR).windows(2).map(|leg| Run::level(leg[0], leg[1], way[from].0 .2)));
        } else {
            k += if way[k].2 == Slope::First && k + 1 < way.len() && open(way, k + 1) { 2 } else { 1 };
            let (a, b) = (way[from].0, way[k - 1].0);
            let pass = PASS[0] + (PASS[1] - PASS[0]) * hash_channel_f64(a.0.to_bits() as i64, a.1.to_bits() as i64, seed ^ draw::LINES, 0);
            let slope = super::Slope { whole: (a.0 - b.0).span(a.1 - b.1), from: a.2, to: b.2, pass };
            runs.push(Run { slope: Some(slope), ..Run::level(flat(a), flat(b), a.2) });
        }
    }
    runs
}

/// The fewest places of a line that leave none of the others further off than `near`.
fn thinned(line: &[(f64, f64)], near: f64) -> Vec<(f64, f64)> {
    let (a, b) = (line[0], line[line.len() - 1]);
    let furthest = (1..line.len() - 1).map(|k| (off_leg(line[k], a, b).0, k)).max_by(|a, b| a.0.total_cmp(&b.0));
    match furthest.filter(|(far, _)| *far > near) {
        Some((_, k)) => {
            let mut kept = thinned(&line[..=k], near);
            kept.pop();
            kept.extend(thinned(&line[k..], near));
            kept
        }
        None => vec![a, b],
    }
}

/// What a way comes to: a landing or a chamber, by its middle in the plan, how far that lies in
/// from the shore, and the chamber and its hall where it is one.
struct End {
    at: At,
    inside: f64,
    room: Option<(usize, Chamber)>,
}

/// A leg of a way in the plan, whether it lies open, an end that it is joined to, whether
/// another way may meet it at either of its places, and what it asks to go along.
struct Leg {
    a: At,
    b: At,
    open: bool,
    of: usize,
    meets: [bool; 2],
    asks: f64,
}

/// What lies at a place of the plan whatever ways are laid: where it is on the island, how far
/// in from the shore, how hard going it is, the height of the highest ground of a landing there
/// and whose that is, those of any whose edge is as near as a way is wide, the heights of those
/// in sight, and the chambers it is in, each with its hall.
struct Land {
    at: (f64, f64),
    lies: (f64, f64),
    inside: f64,
    hard: f64,
    top: Option<(f64, usize)>,
    rims: Vec<(f64, usize)>,
    levels: Vec<f64>,
    rooms: Vec<(usize, usize)>,
}

/// What the ways laid so far add there: the heights of any level in sight, and how high each is
/// that runs close by, with the leg that is.
struct Laid {
    levels: Vec<f64>,
    ways: Vec<(f64, u32)>,
}

/// The ways of an island as they are laid.
struct Net {
    seed: u64,
    shore: Vec<(f64, f64)>,
    /// The ground of the landings in the plan, each circle with whose it is.
    grounds: Vec<(Point, usize)>,
    ends: Vec<End>,
    /// The first of all that each end is joined to.
    with: Vec<usize>,
    legs: Vec<Leg>,
    ways: Vec<Vec<Trod>>,
    /// The first of the places, how many lie in a row, and what is known of each.
    first: (i32, i32),
    row: usize,
    lands: Vec<Option<Box<Land>>>,
    laid: Vec<Option<Box<Laid>>>,
}

/// Where a place of the lattice lies in the plan, and the one nearest a place there.
fn place(i: i32, j: i32) -> (f64, f64) {
    (HALF * (i as f64 + j as f64 / 2.0), HALF * ROW * j as f64)
}

fn nearest((x, y): (f64, f64)) -> (i32, i32) {
    let j = (y / (HALF * ROW)).round();
    ((x / HALF - j / 2.0).round() as i32, j as i32)
}

/// A place and a height, to the bit.
fn bits((x, y, z): At) -> [u64; 3] {
    [x, y, z].map(f64::to_bits)
}

fn apart(a: At, b: At) -> f64 {
    (a.0 - b.0).span(a.1 - b.1)
}

impl Net {
    fn new(cloud: &Cloud, claims: &Claims, owns: &[usize], halls: &[Hall]) -> Self {
        let seed = cloud.seed;
        let shore: Vec<(f64, f64)> = cloud.shore.iter().map(|&at| strayed(at, seed)).collect();
        let end = |at: At, room| End { at, inside: shored(&shore, flat(at)).0, room };
        let landings = owns.iter().map(|&i| &claims.points[i]).map(|p| end((p.x, p.y, p.z), None));
        let rooms = halls.iter().enumerate().flat_map(|(h, hall)| hall.chambers.iter().map(move |chamber| (h, *chamber))).map(|(h, chamber)| {
            let Point { x, y, z, .. } = placed(&chamber.landing, seed);
            end((x, y, z), Some((h, chamber)))
        });
        let ends: Vec<End> = landings.chain(rooms).collect();
        let grounds = owns.iter().enumerate().flat_map(|(k, &i)| claims.circles(i).map(move |circle| (circle, k))).collect();
        // As far past the shore as a way is looked for at.
        const PAST: i32 = 12;
        let span = |of: fn((i32, i32)) -> i32| {
            let all = || shore.iter().map(|&at| of(nearest(at)));
            (all().min().unwrap_or(0) - PAST, all().max().unwrap_or(0) + PAST)
        };
        let ((li, hi), (lj, hj)) = (span(|at| at.0), span(|at| at.1));
        let (row, rows) = ((hi - li + 1) as usize, (hj - lj + 1) as usize);
        // The middle of each, where its ways meet, has its place from the first as any way has.
        let legs = ends.iter().enumerate().map(|(of, end)| Leg { a: end.at, b: end.at, open: false, of, meets: [false; 2], asks: 0.0 }).collect();
        Net {
            seed,
            shore,
            grounds,
            with: (0..ends.len()).collect(),
            ends,
            legs,
            ways: Vec::new(),
            first: (li, lj),
            row,
            lands: std::iter::repeat_with(|| None).take(row * rows).collect(),
            laid: std::iter::repeat_with(|| None).take(row * rows).collect(),
        }
    }

    /// Takes a place of the lattice for one to be looked at, and says which of all it is: none
    /// where it is past them.
    fn look(&mut self, i: i32, j: i32) -> Option<usize> {
        let (a, b) = (usize::try_from(i - self.first.0).ok()?, usize::try_from(j - self.first.1).ok()?);
        let at = a + b * self.row;
        if a >= self.row || at >= self.lands.len() {
            return None;
        }
        if self.laid[at].is_none() {
            if self.lands[at].is_none() {
                self.lands[at] = Some(Box::new(self.land(place(i, j))));
            }
            self.laid[at] = Some(Box::new(self.laid_by(place(i, j))));
        }
        Some(at)
    }

    /// What is known of a place that was looked at.
    fn seen(&self, at: usize) -> (&Land, &Laid) {
        (self.lands[at].as_ref().unwrap(), self.laid[at].as_ref().unwrap())
    }

    fn land(&self, at: (f64, f64)) -> Land {
        let (x, y) = at;
        // As [`unstrayed`], as near as a step's steepness is told by.
        let lies = (0..12).fold(at, |place, _| {
            let (px, py) = strayed(place, self.seed);
            (place.0 + 0.8 * (x - px), place.1 + 0.8 * (y - py))
        });
        let inside = shored(&self.shore, at).0;
        let wave = |k: usize| simplex_2d(x / WAVES[k], y / WAVES[k], self.seed ^ noise::GOING[k]);
        let hard = 1.0 + HARD * smoothstep(0.5 + 0.75 * wave(0) + 0.34 * wave(1)) + 0.25 * (INSHORE - inside).clamp(0.0, INSHORE);
        let mut top = None::<(f64, usize)>;
        let (mut rims, mut levels) = (Vec::new(), Vec::new());
        for &(Point { x: gx, y: gy, z, wide, .. }, of) in &self.grounds {
            let far = (gx - x).span(gy - y) - wide;
            if far <= 0.0 {
                if top.is_none_or(|(top, _)| z > top) {
                    top = Some((z, of));
                }
                continue;
            }
            if far <= ROAD {
                rims.push((z, of));
            }
            if far <= SIGHT && !levels.contains(&z) {
                levels.push(z);
            }
        }
        // What lies under the highest ground there is not there.
        rims.retain(|&(z, _)| top.is_none_or(|(top, _)| z > top));
        let rooms = self.ends.iter().enumerate().filter_map(|(k, end)| end.room.filter(|(_, chamber)| chamber.holds(lies)).map(|(hall, _)| (k, hall))).collect();
        Land { at, lies, inside, hard, top, rims, levels, rooms }
    }

    fn laid_by(&self, at: (f64, f64)) -> Laid {
        let mut laid = Laid { levels: Vec::new(), ways: Vec::new() };
        for (k, leg) in self.legs.iter().enumerate().filter(|(_, leg)| leg.tells(at)) {
            let (far, z) = beside_leg(at, leg.a, leg.b);
            if far < CLOSE {
                laid.ways.push((z, k as u32));
            }
            if leg.open && leg.a.2 == leg.b.2 && far < SIGHT && !laid.levels.contains(&z) {
                laid.levels.push(z);
            }
        }
        laid
    }

    /// How a way that leaves the end `home` lies at a place at a height, and on whose ground or in
    /// whose it is there: none where it has no place.
    fn lies(&self, (land, laid): (&Land, &Laid), z: f64, home: u16) -> Option<(Lie, Option<usize>)> {
        if z < LOW || !self.rooms_clear(land, z, home) {
            return None;
        }
        let (mut lie, mut of) = match land.top {
            None => (Lie::Open, None),
            Some((top, k)) if (top - z).abs() <= 1.0 => (Lie::Open, Some(k)),
            Some((top, _)) if top < z => return None,
            Some((top, _)) if top - z >= COVER => (Lie::Rock, None),
            Some((_, k)) => (Lie::Cut, Some(k)),
        };
        // All of its width is on the island, or it is on ground or a floor whose middle lies as
        // far out, as near as the places tell.
        let on = of.filter(|_| lie == Lie::Open).into_iter().chain(land.rooms.iter().map(|room| room.0).filter(|&k| (self.ends[k].at.2 - z).abs() <= 1.0));
        if land.inside < on.map(|k| self.ends[k].inside - HALF).fold(ROAD, f64::min) {
            return None;
        }
        for &(rim, k) in &land.rims {
            if (rim - z).abs() <= JUMP as f64 || rim - z >= COVER {
                continue;
            }
            if rim < z || of.is_some_and(|of| of != k) {
                return None;
            }
            (lie, of) = (Lie::Cut, Some(k));
        }
        for &(way, k) in &laid.ways {
            let off = (way - z).abs();
            if off <= 1.0 {
                continue;
            }
            if off < PASSES {
                return None;
            }
            if lie == Lie::Open && self.legs[k as usize].open {
                lie = Lie::Rock;
            }
        }
        Some((lie, of))
    }

    /// Whether a height at a place is on the floor of each hall there or clear of it, with rock
    /// between. Into the floor of the one that it leaves a way may be cut.
    fn rooms_clear(&self, land: &Land, z: f64, home: u16) -> bool {
        land.rooms.iter().all(|&(_, hall)| {
            let floors = land.rooms.iter().filter(|room| room.1 == hall).map(|room| self.ends[room.0].at.2);
            let (low, high) = floors.fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), floor| (low.min(floor), high.max(floor)));
            let own = self.ends.get(home as usize).is_some_and(|end| end.room.is_some_and(|room| room.0 == hall));
            z >= high + PASSES || z <= low - APART || z <= high + 1.0 && (own || z >= low - 1.0)
        })
    }

    /// The chamber on whose floor a height at a place is, of those `whose` lets be.
    fn floor(&self, land: &Land, z: f64, whose: impl Fn(usize) -> bool) -> Option<usize> {
        land.rooms.iter().map(|room| room.0).find(|&k| (self.ends[k].at.2 - z).abs() <= 1.0 && whose(k) && self.ends[k].room.is_some_and(|(_, chamber)| chamber.within(land.lies) >= 0.0))
    }

    /// Whether a way that leaves the end `home` lies one way all along from a place to another,
    /// level at the height of that.
    fn straight(&self, a: At, b: At, home: u16, lie: Lie) -> bool {
        paces(&[a, b]).into_iter().all(|at| self.lies((&self.land(flat(at)), &self.laid_by(flat(at))), b.2, home).is_some_and(|found| found.0 == lie))
    }

    /// Lays a way between two ends or what is joined to them, which are one from there on.
    fn lay(&mut self, Found { way, ends: [one, other] }: Found) {
        let meets = |k: usize| {
            let through = |lie: Lie| (k - 1..=k + 1).all(|k| way[k].1 == lie);
            k > 0 && k + 1 < way.len() && (through(Lie::Rock) || through(Lie::Open) && way[k - 1].0 .2 == way[k].0 .2 && way[k].0 .2 == way[k + 1].0 .2)
        };
        let first = self.legs.len();
        for k in 1..way.len() {
            let (a, b, open) = (way[k - 1].0, way[k].0, open(&way, k));
            self.legs.push(Leg { a, b, open, of: one, meets: [meets(k - 1), meets(k)], asks: apart(a, b) * if open { EVEN } else { BORED } });
        }
        // What was seen of the places it tells of is looked at again.
        for at in 0..self.laid.len() {
            if self.laid[at].is_some() && self.lands[at].as_ref().is_some_and(|land| self.legs[first..].iter().any(|leg| leg.tells(land.at) && beside_leg(land.at, leg.a, leg.b).0 < SIGHT)) {
                self.laid[at] = None;
            }
        }
        let (one, other) = (self.with[one].min(self.with[other]), self.with[one].max(self.with[other]));
        self.with.iter_mut().filter(|with| **with == other).for_each(|with| *with = one);
        if way.len() > 1 {
            self.ways.push(way);
        }
    }

    /// Lays ways until all are one: what is joined to the fewest looks first, and of those the
    /// highest. One that found none looks again when there is more to find.
    fn join_all(&mut self) {
        let mut shut: HashMap<usize, usize> = HashMap::new();
        while self.with.iter().any(|&with| with != self.with[0]) {
            // How many each lot is, and how high the highest of it.
            let mut lots: BTreeMap<usize, (usize, f64)> = BTreeMap::new();
            for (&with, end) in self.with.iter().zip(&self.ends) {
                let lot = lots.entry(with).or_insert((0, f64::NEG_INFINITY));
                *lot = (lot.0 + 1, lot.1.max(end.at.2));
            }
            let free = lots.into_iter().filter(|(lot, _)| shut.get(lot).is_none_or(|&at| at < self.ways.len()));
            let first = free.min_by(|(a, (few, high)), (b, (other, low))| shut.contains_key(a).cmp(&shut.contains_key(b)).then(few.cmp(other)).then(low.total_cmp(high)));
            let Some((lot, _)) = first else { break };
            match Search::from_lot(self, lot).run() {
                Some(found) => self.lay(found),
                None => {
                    shut.insert(lot, self.ways.len());
                }
            }
        }
    }

    /// Lays a further way from each end that has one worth it.
    fn further(&mut self) {
        for end in 0..self.ends.len() {
            if let Some(found) = Search::further(self, end).and_then(Search::run) {
                self.lay(found);
            }
        }
    }

    /// What it asks to go from an end to each place of the ways, by them.
    fn round(&self, from: usize) -> HashMap<[u64; 3], f64> {
        // Told in so many parts of a tile, so that one sum is another's to the bit.
        const PARTS: f64 = 256.0;
        let mut on: HashMap<[u64; 3], Vec<([u64; 3], u64)>> = HashMap::new();
        for leg in &self.legs {
            let asks = (leg.asks * PARTS) as u64;
            on.entry(bits(leg.a)).or_default().push((bits(leg.b), asks));
            on.entry(bits(leg.b)).or_default().push((bits(leg.a), asks));
        }
        // Those that meet at one place level with each other are joined there.
        let mut met: BTreeMap<[u64; 2], BTreeSet<[u64; 3]>> = BTreeMap::new();
        for at in self.legs.iter().flat_map(|leg| [leg.a, leg.b]).map(bits) {
            met.entry([at[0], at[1]]).or_default().insert(at);
        }
        for places in met.values().filter(|places| places.len() > 1) {
            for (a, b) in places.iter().flat_map(|a| places.iter().map(move |b| (a, b))) {
                if a != b && (f64::from_bits(a[2]) - f64::from_bits(b[2])).abs() <= 1.0 {
                    on.entry(*a).or_default().push((*b, 0));
                }
            }
        }
        let mut round = HashMap::new();
        let mut open = BTreeSet::from([(0, bits(self.ends[from].at))]);
        while let Some((gone, at)) = open.pop_first() {
            if round.contains_key(&at) {
                continue;
            }
            round.insert(at, gone as f64 / PARTS);
            open.extend(on.get(&at).into_iter().flatten().filter(|(to, _)| !round.contains_key(to)).map(|&(to, asks)| (gone + asks, to)));
        }
        round
    }
}

impl Leg {
    /// Whether it may tell of a place, by what is soon known.
    fn tells(&self, (x, y): (f64, f64)) -> bool {
        const REACH: f64 = SIGHT + BORE;
        (self.a.0 - x).abs() <= REACH && (self.a.1 - y).abs() <= REACH
    }
}

/// A way that was found, and the two ends it joins, each one of its lot.
struct Found {
    way: Vec<Trod>,
    ends: [usize; 2],
}

/// A place a way has got to as it is looked for: the lattice's, by what is known of it, and
/// where that is, how high and where on the island; which of the twelve ways it came by and how
/// it lies; the slope it is of; the end whose ground it has come on to or is cut into, and the
/// one it left, still on whose ground it is or not; the step before, and one further back; and
/// what it has asked, by what is easy going and by what the ways laid are told by, and how long
/// it is, in tiles.
#[derive(Clone, Copy)]
struct Step {
    i: i32,
    j: i32,
    at: At,
    lies: (f64, f64),
    way: u8,
    lie: Lie,
    slope: Slope,
    to: u16,
    home: u16,
    at_home: bool,
    from: u32,
    skip: u32,
    depth: u32,
    asked: f64,
    told: f64,
    long: f64,
}

impl Step {
    /// What it is to be gone on from: where, how high and how, by whichever way it came.
    fn key(&self) -> u64 {
        let sloped = u64::from(self.slope != Slope::None);
        cell(self.i, self.j, self.at.2.round() as i64) | (self.lie as u64) << 36 | sloped << 38 | u64::from(self.at_home) << 39 | u64::from(self.to) << 40
    }

    /// The ways to have come there by that leave no more to find by its own.
    fn alike(&self) -> u16 {
        match self.way {
            ANY => 1 << ANY,
            way => [0, 1, 11].iter().fold(1 << ANY, |ways, turn| ways | 1 << ((way + turn) % 12)),
        }
    }
}

/// A place of the lattice and a height as one number.
fn cell(i: i32, j: i32, z: i64) -> u64 {
    ((i >> 1) + 2048) as u64 | (((j >> 1) + 2048) as u64) << 12 | ((z + 64) as u64) << 24
}

/// How a number that is a place already is told from others: soon.
#[derive(Default)]
struct Quick(u64);

impl std::hash::Hasher for Quick {
    fn finish(&self) -> u64 {
        self.0 ^ self.0 >> 29
    }

    fn write(&mut self, bytes: &[u8]) {
        bytes.iter().for_each(|&byte| self.write_u64(byte.into()));
    }

    fn write_u64(&mut self, key: u64) {
        self.0 = (self.0.rotate_left(23) ^ key).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    }
}

type Quickly<T> = HashMap<u64, T, std::hash::BuildHasherDefault<Quick>>;

/// One way as it is looked for, from a lot of ends that are joined and the ways that join them,
/// or from one end for a further way: the nearest first, by what it has asked and has left.
struct Search<'n> {
    net: &'n mut Net,
    /// Which ends it is from.
    own: Vec<bool>,
    /// For a further way, what each place of the ways asks to go to by them, and the most one may
    /// ask to each that may be worth it.
    round: Option<HashMap<[u64; 3], f64>>,
    spared: Vec<(At, f64)>,
    /// Places that it may come to, a few of those near each other.
    goals: Vec<At>,
    steps: Vec<Step>,
    open: BinaryHeap<Reverse<(u64, u32)>>,
    /// The ways each place was gone on from by.
    gone: Quickly<u16>,
    left: Quickly<f64>,
    spare: Quickly<f64>,
}

impl<'n> Search<'n> {
    fn from_lot(net: &'n mut Net, lot: usize) -> Self {
        let own: Vec<bool> = net.with.iter().map(|&with| with == lot).collect();
        let goals = goals(net, |of| !own[of]);
        Search { own, goals, round: None, spared: Vec::new(), steps: Vec::new(), open: BinaryHeap::new(), gone: HashMap::default(), left: HashMap::default(), spare: HashMap::default(), net }
    }

    /// The same from one end for a further way: none where none can be worth it, however
    /// straight it went from wherever by the ways there are.
    fn further(net: &'n mut Net, end: usize) -> Option<Self> {
        let round = net.round(end);
        let from: Vec<(At, f64)> = net.legs.iter().flat_map(|leg| [leg.a, leg.b]).filter_map(|at| Some((at, *round.get(&bits(at))?))).collect();
        let most = goals(net, |of| of != end).into_iter().filter_map(|at| Some((at, SPARED * round.get(&bits(at))?)));
        let spared: Vec<(At, f64)> = most.filter(|&(goal, most)| from.iter().any(|&(at, gone)| gone + least(at, goal, 0.0) < most)).collect();
        let own = (0..net.ends.len()).map(|of| of == end).collect();
        let goals: Vec<At> = spared.iter().map(|goal| goal.0).collect();
        (!goals.is_empty()).then(|| Search { own, goals, round: Some(round), spared, steps: Vec::new(), open: BinaryHeap::new(), gone: HashMap::default(), left: HashMap::default(), spare: HashMap::default(), net })
    }

    /// The way that asks the least, as near as it is looked for: none where there is none.
    fn run(mut self) -> Option<Found> {
        let most = if self.round.is_some() { SOON } else { LONG };
        self.begin();
        let mut looked = 0;
        while let Some(Reverse((_, on))) = self.open.pop() {
            let step = self.steps[on as usize];
            let gone = self.gone.entry(step.key()).or_insert(0);
            if *gone & step.alike() != 0 {
                continue;
            }
            *gone |= 1 << step.way;
            looked += 1;
            if looked > most {
                break;
            }
            if !self.clear_of_itself(step.from, step.at, step.long, step.lie) {
                continue;
            }
            if let Some((end, of)) = self.comes(on) {
                return Some(self.found(on, end, of));
            }
            self.go_on(on);
        }
        None
    }

    /// Takes the places it leaves from: about the middle of each of its ends, and along its ways,
    /// or for a further way along all, by as far as it goes with them.
    fn begin(&mut self) {
        for k in (0..self.own.len()).filter(|&k| self.own[k]).collect::<Vec<_>>() {
            let at = self.net.ends[k].at;
            let lie = if self.net.ends[k].room.is_some() { Lie::Rock } else { Lie::Open };
            let root = Step { i: 0, j: 0, at, lies: flat(at), way: ANY, lie, slope: Slope::None, to: NONE, home: k as u16, at_home: true, from: START, skip: START, depth: 0, asked: 0.0, told: 0.0, long: 0.0 };
            let from = self.steps.len() as u32;
            self.steps.push(root);
            let (i, j) = nearest(flat(at));
            for (i, j) in (i - 3..=i + 3).flat_map(|i| (j - 3..=j + 3).map(move |j| (i, j))).filter(|(i, j)| i & 1 == 0 && j & 1 == 0) {
                let (x, y) = place(i, j);
                let there = (x, y, at.2);
                let long = apart(at, there);
                if long > 2.5 * HALF || !self.net.straight(at, there, k as u16, lie) {
                    continue;
                }
                let Some(seen) = self.net.look(i, j) else { continue };
                let asked = long * if lie == Lie::Open { EVEN } else { BORED };
                self.push(Step { i, j, at: there, lies: self.net.seen(seen).0.lies, from, skip: from, depth: 1, asked, told: asked, long, ..root });
            }
        }
        let mut met = HashSet::new();
        let along: Vec<(At, bool)> = self.net.legs.iter().filter(|leg| self.round.is_some() || self.own[leg.of]).flat_map(|leg| [(leg.a, leg.open, leg.meets[0]), (leg.b, leg.open, leg.meets[1])]).filter(|end| end.2).map(|end| (end.0, end.1)).collect();
        for (at, open) in along {
            let (i, j) = nearest(flat(at));
            let asked = self.round.as_ref().map_or(Some(0.0), |round| round.get(&bits(at)).copied());
            if let Some((asked, seen)) = asked.filter(|_| met.insert(bits(at))).zip(self.net.look(i, j)) {
                let lie = if open { Lie::Open } else { Lie::Rock };
                self.push(Step { i, j, at, lies: self.net.seen(seen).0.lies, way: ANY, lie, slope: Slope::None, to: NONE, home: NONE, at_home: false, from: START, skip: START, depth: 0, asked, told: asked, long: 0.0 });
            }
        }
    }

    /// Takes a step for one to be gone on from, where that is worth looking at.
    fn push(&mut self, step: Step) {
        if self.gone.get(&step.key()).is_some_and(|gone| gone & step.alike() != 0) || self.spent(step.i, step.j, step.at, step.told) {
            return;
        }
        const THREE: f64 = 3.0;
        let goals = &self.goals;
        let left = *self.left.entry(cell(step.i, step.j, (step.at.2 / THREE).floor() as i64)).or_insert_with(|| {
            // What a way asks a tile and a level at the least, and how near it is there.
            let to = |goal: &At| (1.2 * (apart(*goal, step.at) - 8.0)).max(3.4 * ((goal.2 - step.at.2).abs() - 5.0));
            goals.iter().map(to).fold(f64::INFINITY, f64::min).max(0.0)
        });
        self.open.push(Reverse((((step.asked + EAGER * left) * 256.0) as u64, self.steps.len() as u32)));
        self.steps.push(step);
    }

    /// Whether a further way that has got to a place for so much is worth its end nowhere.
    fn spent(&mut self, i: i32, j: i32, at: At, told: f64) -> bool {
        const THREE: f64 = 3.0;
        let spared = &self.spared;
        self.round.is_some() && told >= *self.spare.entry(cell(i, j, (at.2 / THREE).floor() as i64)).or_insert_with(|| {
            spared.iter().map(|&(goal, most)| most - least(at, goal, THREE)).fold(f64::NEG_INFINITY, f64::max)
        })
    }

    /// Goes on from a step by every way that has a place.
    fn go_on(&mut self, on: u32) {
        let step = self.steps[on as usize];
        let Some(here) = self.net.look(step.i, step.j) else { return };
        // The heights it may go to over ground it makes: those of what is in sight, and the next
        // terrace up and down.
        let mut rises: Vec<f64> = Vec::new();
        if step.lie == Lie::Open && step.slope == Slope::None {
            let (land, laid) = self.net.seen(here);
            rises.extend(land.levels.iter().chain(&laid.levels).map(|z| z - step.at.2).filter(|rise| rise.abs() > 0.01 && rise.abs() < PLATFORM));
            rises.extend([PLATFORM, -PLATFORM]);
        }
        let turns = match step.way {
            ANY => 0..=11,
            _ => -2..=2,
        };
        for turn in turns {
            let (way, turned) = match step.way {
                ANY => (turn as u8, 0),
                way => ((i32::from(way) + turn).rem_euclid(12) as u8, turn.unsigned_abs() as usize),
            };
            for rise in [0.0, RISE, -RISE] {
                if let Some(next) = self.next(&step, on, way, rise, Slope::None, TURNS[turned]) {
                    self.push(next);
                }
            }
            if turned > 1 {
                continue;
            }
            for &rise in &rises {
                // As steep as a way is, a slope of more than half a terrace takes two steps.
                if rise.abs() <= PLATFORM / 2.0 {
                    if let Some(next) = self.next(&step, on, way, rise, Slope::Whole, TURNS[turned]) {
                        self.push(next);
                    }
                    continue;
                }
                let Some(half) = self.next(&step, on, way, rise / 2.0, Slope::First, TURNS[turned]) else { continue };
                // Straight on, as the land beside a slope is made of it whole.
                let from = self.steps.len() as u32;
                if let Some(next) = self.next(&half, from, way, rise / 2.0, Slope::Second, 0.0) {
                    self.steps.push(half);
                    self.push(next);
                }
            }
        }
    }

    /// The step on from one by a way and so far up, of a slope over ground it makes or of none:
    /// none where it has no place all along.
    fn next(&mut self, step: &Step, on: u32, way: u8, rise: f64, slope: Slope, turned: f64) -> Option<Step> {
        let (a, b) = ON[way as usize];
        let (i, j) = (step.i + 2 * a, step.j + 2 * b);
        let end = self.net.look(i, j)?;
        let (land, laid) = self.net.seen(end);
        // Over ground it makes it goes level but by a slope: only what has the place is gone in and
        // out of at any other rise.
        if slope == Slope::None && rise != 0.0 && step.lie == Lie::Open && land.top.is_none() && land.rims.is_empty() && laid.ways.is_empty() {
            return None;
        }
        // What comes up to within a level of a landing's ground is on that.
        let z = step.at.2 + rise;
        let z = land.top.map(|top| top.0).filter(|top| slope == Slope::None && (top - z).abs() <= 1.0).unwrap_or(z);
        let (at, lies, hard, top) = ((land.at.0, land.at.1, z), land.lies, land.hard, land.top.is_some());
        let long = if way % 2 == 0 { BORE } else { BORE * ROW };
        if self.spent(i, j, at, step.told + long * EVEN) {
            return None;
        }
        let middle = self.net.look(step.i + a, step.j + b)?;
        let through = self.net.seen(middle).0.lies;
        let far = (2.0 * (through.0 - lies.0).span(through.1 - lies.1)).min((step.lies.0 - lies.0).span(step.lies.1 - lies.1));
        if rise.abs() > STEEP * far {
            return None;
        }
        let (lie, of) = self.net.lies(self.net.seen(end), z, step.home)?;
        let (_, by) = self.net.lies(self.net.seen(middle), (step.at.2 + z) / 2.0, step.home)?;
        let open = lie == Lie::Open && step.lie == Lie::Open;
        if open != (slope != Slope::None) && z != step.at.2 {
            return None;
        }
        if slope != Slope::None && !open {
            return None;
        }
        // Once on the ground of another it goes to that and nowhere else, and it is cut into that
        // of the end it left, before it is off that, or of the one it comes to.
        let own = &self.own;
        let floor = self.net.floor(self.net.seen(end).0, z, |k| !own[k]);
        let mut to = step.to;
        for k in [by, of, floor].into_iter().flatten() {
            if !self.own[k] {
                if to != NONE && to != k as u16 {
                    return None;
                }
                to = k as u16;
            } else if self.net.ends[k].room.is_none() && (self.net.ends[k].at.2 - z).abs() > 1.0 && !(step.at_home && k == usize::from(step.home)) {
                return None;
            }
        }
        let asks = match lie {
            Lie::Open if top => FLAT,
            Lie::Open => hard,
            _ => BORED,
        };
        let mouth = if (lie == Lie::Open) == (step.lie == Lie::Open) { 0.0 } else { MOUTH };
        // The step to skip back to: as far again as the last skipped, or the one before.
        let back = |at: u32| if at == START { (0, START) } else { (self.steps[at as usize].depth, self.steps[at as usize].skip) };
        let from = (step.depth, step.skip);
        let last = back(from.1);
        let skip = if from.1 != START && last.1 != START && from.0 - last.0 == last.0 - back(last.1).0 { last.1 } else { on };
        Some(Step {
            i,
            j,
            at,
            lies,
            way,
            lie,
            slope,
            to,
            home: step.home,
            at_home: step.at_home && of == Some(usize::from(step.home)),
            from: on,
            skip,
            depth: step.depth + 1,
            asked: step.asked + turned + CLIMB * (z - step.at.2).abs() + long * asks + mouth,
            // As the ways laid are told, or one would seem worth laying over again.
            told: step.told + long * if open { EVEN } else { BORED },
            long: step.long + long,
        })
    }

    /// Whether a way that has got as far as the step `from` has a place with itself, as with any
    /// other, where it goes on to when it is so `long`.
    fn clear_of_itself(&self, from: u32, to: At, long: f64, lie: Lie) -> bool {
        // As far back as it is still by the last of itself.
        const BY: f64 = 1.5 * CLOSE;
        let mut at = from;
        while at != START {
            let was = &self.steps[at as usize];
            let far = apart(was.at, to);
            if long - was.long >= BY && far < CLOSE && !((to.2 - was.at.2).abs() >= PASSES && (was.lie != Lie::Open || lie != Lie::Open)) {
                return false;
            }
            // None of it is near for as long back as it takes to come from where it is.
            at = match was.skip {
                START => was.from,
                skip if was.long - self.steps[skip as usize].long + CLOSE <= far => skip,
                _ => was.from,
            };
        }
        true
    }

    /// Where a step has come to something its way may end at: the place, and which end that is
    /// or is joined to.
    fn comes(&mut self, on: u32) -> Option<(At, usize)> {
        let step = self.steps[on as usize];
        if step.slope != Slope::None {
            return None;
        }
        let here = self.net.look(step.i, step.j)?;
        let (land, laid) = self.net.seen(here);
        // On the ground or the floor of another, straight over that to its middle.
        if step.to != NONE {
            let k = usize::from(step.to);
            let end = self.net.ends[k].at;
            let there = (step.at.2 - end.2).abs() <= 1.0 && (land.top.is_some_and(|top| top.1 == k) || self.net.floor(land, step.at.2, |of| of == k).is_some());
            if there && self.worth(&step, end) && self.ends_at(on, end) {
                return Some((end, k));
            }
        }
        // By a way of others, or for a further way of any, on to that.
        const NEAR: f64 = 8.0;
        let mut met: Vec<(f64, At, usize)> = Vec::new();
        for &(z, k) in &laid.ways {
            let leg = &self.net.legs[k as usize];
            if (z - step.at.2).abs() > 1.0 || leg.open != (step.lie == Lie::Open) || self.round.is_none() && self.own[leg.of] {
                continue;
            }
            let places = [(leg.a, leg.meets[0]), (leg.b, leg.meets[1])].into_iter().filter(|&(end, meets)| meets && (end.2 - step.at.2).abs() <= 1.0);
            met.extend(places.map(|(end, _)| (apart(end, step.at), end, leg.of)).filter(|&(far, end, _)| far <= NEAR && self.worth(&step, end)));
        }
        met.sort_by(|a, b| a.0.total_cmp(&b.0));
        met.into_iter().find(|&(_, end, _)| self.ends_at(on, end)).map(|(_, end, of)| (end, of))
    }

    /// Whether the way of a step goes straight on from that to an end of it, with a place all along.
    fn ends_at(&self, on: u32, end: At) -> bool {
        let step = &self.steps[on as usize];
        self.net.straight(step.at, end, step.home, step.lie) && paces(&[step.at, end]).into_iter().all(|at| self.clear_of_itself(on, at, step.long + apart(step.at, at), step.lie))
    }

    /// Whether a further way is worth it that goes straight on from a step to an end.
    fn worth(&self, step: &Step, end: At) -> bool {
        let told = step.told + apart(step.at, end) * if step.lie == Lie::Open { EVEN } else { BORED };
        self.round.as_ref().is_none_or(|round| round.get(&bits(end)).is_some_and(|round| told < SPARED * round))
    }

    /// The way of a step, on to where it ends.
    fn found(&self, on: u32, end: At, of: usize) -> Found {
        let back = |at: u32| Some(at).filter(|&at| at != START);
        let trail: Vec<&Step> = std::iter::successors(back(on), |&at| back(self.steps[at as usize].from)).map(|at| &self.steps[at as usize]).collect();
        let step = trail[0];
        let root = trail[trail.len() - 1];
        let from = if root.home != NONE { usize::from(root.home) } else { self.own.iter().position(|&own| own).unwrap_or(0) };
        let mut way: Vec<Trod> = trail.iter().rev().map(|step| (step.at, step.lie, step.slope)).collect();
        // Its last leg in steps as the rest, to the bit where that ends.
        let far = apart(step.at, end);
        let count = (far / BORE).ceil() as usize;
        way.extend((1..count).map(|k| k as f64 / count as f64).map(|on| ((step.at.0 + (end.0 - step.at.0) * on, step.at.1 + (end.1 - step.at.1) * on, step.at.2), step.lie, Slope::None)));
        if far > 0.0 {
            way.push((end, step.lie, Slope::None));
        }
        // What it ends off the height of that its last slope takes up.
        let last = way.len() - 1;
        let off = end.2 - step.at.2;
        if off != 0.0 {
            let slope = (1..last).rev().find(|&k| way[k].0 .2 != way[k - 1].0 .2).unwrap_or(way.len().div_ceil(2).min(last));
            way[slope..last].iter_mut().for_each(|trod| trod.0 .2 += off);
        }
        way[last].0 .2 = end.2;
        Found { way, ends: [from, of] }
    }
}

/// Where a way may come to: the middles of the ends that `may` be, and a few of the places the
/// ways joined to them may be met at.
fn goals(net: &Net, may: impl Fn(usize) -> bool) -> Vec<At> {
    let mut about = HashSet::new();
    let mut few = |&(x, y, z): &At| about.insert([x / 12.0, y / 12.0, z / 4.0].map(|at| at.floor() as i32));
    let middles = net.ends.iter().enumerate().filter(|&(of, _)| may(of)).map(|(_, end)| end.at);
    let along = net.legs.iter().filter(|leg| may(leg.of)).flat_map(|leg| [(leg.a, leg.meets[0]), (leg.b, leg.meets[1])]).filter(|end| end.1).map(|end| end.0);
    let along: Vec<At> = along.filter(|at| few(at)).collect();
    middles.chain(along).collect()
}

/// The least a way may ask from one place to another that is within `off` levels of its height.
fn least(a: At, b: At, off: f64) -> f64 {
    EVEN * apart(a, b).max(((a.2 - b.2).abs() - off) / GRADED)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is needed joins all there is with no way too many, and each further one is worth it
    /// by those there were.
    #[test]
    fn all_is_joined_and_then_eased() {
        let lattice = HexLattice::new(ISLAND_CELL);
        let mut further = 0;
        for cell in [(0, 0), (1, 1), (-2, -1), (0, -1)] {
            let Some(cloud) = Cloud::drawn(&Continent::of(&lattice, continent::region(cell), crate::WORLD_SEED), cell, crate::WORLD_SEED, &Shaping::BUILT) else { continue };
            let claims = Claims::of(&cloud);
            let owns: Vec<usize> = claims.keeps.iter().copied().filter(|&i| !claims.covered(i)).collect();
            let chambers: Vec<Chamber> = claims.keeps.iter().filter(|&&i| claims.covered(i)).map(|&i| Chamber::of(&claims.given[i])).collect();
            let mut net = Net::new(&cloud, &claims, &owns, &Hall::all(chambers.iter()));
            net.join_all();
            assert!(net.with.iter().all(|&with| with == net.with[0]), "the island of {cell:?} is in parts");
            assert_eq!(net.ways.len() + 1, net.ends.len());
            for end in 0..net.ends.len() {
                if let Some(found) = Search::further(&mut net, end).and_then(Search::run) {
                    let round = net.round(end);
                    let last = found.way[found.way.len() - 1].0;
                    let long: f64 = (1..found.way.len()).map(|k| apart(found.way[k - 1].0, found.way[k].0)).sum();
                    assert!(long * EVEN < SPARED * round[&bits(last)], "a way of {long:.0} tiles saves too little on {cell:?}");
                    net.lay(found);
                    further += 1;
                }
            }
        }
        assert!(further > 0, "nothing is eased");
    }
}
