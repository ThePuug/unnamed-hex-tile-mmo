//! What an island's cloud is drawn from.
//!
//! **An island's shape is grown** ([`Plan`]): a few areas, each beside one before it, melted
//! into one land and bent as a whole. What it is grown by is drawn once for all of it, how
//! many areas and how unlike, how far apart, how they string out and curl, so islands differ
//! in kind as well as in arrangement, and no shape is ever named. Each area has a height of
//! its own, so where an island stands high goes by its shape and is told by no rule either.
//! What the islands beside it leave of that shape is [`crate::continent`]'s.
//!
//! Drawn from one set of odds, every island would still hold the same things. So
//! each is drawn to a **character** ([`Character`]): most have a lead, one trait gone all the
//! way to an end of it, and a second trait that goes some of the way against it. What
//! is in neither lies near the middle, since a thing is remembered by what it has one
//! or two of and not by a little of all.
//!
//! **A character is the shape of the ground and nothing else.** What grows on it, how
//! wet it is and what it is coloured go by none of it, or two things that might each
//! differ would differ as one. Those are its biome's ([`crate::biome`]).
//!
//! **No two islands beside each other share a lead.** The cells are parted into four lots
//! no two neighbours are of one of, and each lot draws from its own.
//!
//! A character sets odds and no more. How high a point stands may go by the area it falls
//! on, and many landings are drawn beside another in the plan, at
//! whatever height each has: what comes of that is the solver's ([`crate::island`]).
//!
//! A crossing is the one point that is put where it is ([`crossing`]): where the coasts of
//! two islands come nearest each other, which each of them works out alike from their
//! outlines alone. Nothing else is drawn with regard to it.

use std::f64::consts::PI;

use common::exact::Exact;
use common::shaping::Shaping;

use crate::island::{draw, shored, strayed, unstrayed, Kind, Point, ASIDE};
use crate::noise::simplex_2d;
use crate::CellId;

/// An end of a trait.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Low,
    Towering,
    Sheer,
    Sloping,
    Solid,
    Hollow,
    Clear,
    Strewn,
    Plain,
    Overhung,
}
use End::*;

/// The traits by their ends: how high it stands, how steep its sides are, how
/// hollow its rock is, how many crags stand on it and how far its ledges jut.
const TRAITS: [[End; 2]; 5] = [[Low, Towering], [Sheer, Sloping], [Solid, Hollow], [Clear, Strewn], [Plain, Overhung]];

/// The leads, a lot to a cell. A lead is what is seen of an
/// island; what one has little of, no caverns or no crags, is only ever a second. One
/// island in eight has no lead, or none would stand out.
const LEADS: [[Option<End>; 2]; 4] = [[Some(Towering), Some(Hollow)], [Some(Low), Some(Overhung)], [Some(Sheer), Some(Strewn)], [Some(Sloping), None]];

/// How far toward its end the second trait goes, and either way at the most each that
/// is neither, where the lead goes the whole of it.
const SECOND: f64 = 0.7;
const ORDINARY: f64 = 0.2;

/// What an island is drawn to.
#[derive(Clone, Copy, Debug)]
pub struct Character {
    pub lead: Option<End>,
    pub second: Option<End>,
    /// How far each trait goes, from -1 at its first end to 1 at its second.
    leans: [f64; TRAITS.len()],
}

impl Character {
    /// The character of the island in `cell`, by `h`, a number from none to one for
    /// each channel of the cell.
    pub(crate) fn of(cell: CellId, h: &impl Fn(u64) -> f64) -> Self {
        fn pick<T: Copy>(from: &[T], share: f64) -> T {
            from[(share * from.len() as f64) as usize]
        }
        let lead = pick(&LEADS[(cell.0.rem_euclid(2) + 2 * cell.1.rem_euclid(2)) as usize], h(draw::LEAD));
        let trait_of = |end: End| TRAITS.iter().position(|ends| ends.contains(&end)).expect("an end of a trait");
        let second = lead.map(|lead| {
            let others: Vec<End> = TRAITS.into_iter().flatten().filter(|&end| trait_of(end) != trait_of(lead)).collect();
            pick(&others, h(draw::SECOND))
        });
        let mut leans = std::array::from_fn(|k| ORDINARY * (2.0 * h(draw::LEANS + k as u64) - 1.0));
        for (end, far) in [(second, SECOND), (lead, 1.0)] {
            if let Some(end) = end {
                let k = trait_of(end);
                leans[k] = if TRAITS[k][0] == end { -far } else { far };
            }
        }
        Character { lead, second, leans }
    }

    /// How high a landing `up` of the way up them stands, before its biome is told: most
    /// stand low and a few high, and more of them high the higher the island.
    pub(crate) fn stands(&self, up: f64) -> f64 {
        let (high, lowly) = (self.leans[0], up * up);
        drawn(LANDING_HIGH, high, lowly + (up - lowly) * high.max(0.0))
    }
}

/// What is drawn between two numbers, at the one end of a trait, in its middle and at
/// its other end.
type Odds = [[f64; 2]; 3];

/// The number `share` of the way between the two of `odds` for a trait gone so far.
fn drawn(odds: Odds, lean: f64, share: f64) -> f64 {
    let (toward, by) = if lean < 0.0 { (odds[0], -lean) } else { (odds[2], lean) };
    let [low, high] = [0, 1].map(|k| odds[1][k] + (toward[k] - odds[1][k]) * by);
    low + (high - low) * share
}

/// How many areas an island is grown of, fewest and one past the most; how wide the narrowest is by
/// the widest; how far on from another the next lies, by how wide the two are, never further than
/// they reach, so all of them are one land; and how far the way on turns at each, one way all along,
/// and how far it strays from that, in radians.
const AREAS: [f64; 2] = [1.0, 9.0];
const EVEN: [f64; 2] = [0.3, 1.0];
const ON: [f64; 2] = [0.45, 1.0];
const CURLS: f64 = 1.0;
const VEERS: f64 = 0.7;

/// How far a place of an island is bent before its areas are asked about it, and over how much each
/// bend turns, by how far it is over the island; and the least and the most of that one has.
const BENT: [(f64, f64); 3] = [(0.24, 0.9), (0.09, 0.32), (0.03, 0.12)];
const RAGGED: [f64; 2] = [0.35, 1.5];

/// How many places across an island as it is grown its coast is looked for at, and how far out, by
/// how far it is over its areas.
const ACROSS: usize = 80;
const OUT: f64 = 1.5;

/// How far apart the places that draw a shore are, in tiles.
const APART: f64 = 22.0;

/// How much land an island has that holds as many places as [`PLACES`] says, in square tiles.
const ROOMY: f64 = 200_000.0;

/// How far a point's height goes by that of the area it lies on, the rest being its own
/// draw's. How many places are drawn for one that suits.
const FORMED: f64 = 0.8;
const TRIES: usize = 60;

/// How many places a [`ROOMY`] island has room for, fewest and most: a
/// crag takes one, and the rest are landings, so many at the least. A
/// smaller island has fewer, but for this share, which it has at any size.
const PLACES: [f64; 2] = [14.0, 23.0];
const LANDINGS: usize = 6;
const ANY_SIZE: f64 = 0.35;

/// How many of an island's landings are summits, drawn before the rest and high, how high
/// each stands, how high any other landing does and how
/// high a spring rises, in levels, by how high the island is.
const SUMMITS: Odds = [[0.0, 1.0], [1.0, 4.0], [3.0, 6.0]];
const SUMMIT_HIGH: Odds = [[14.0, 28.0], [40.0, 120.0], [90.0, 150.0]];
const LANDING_HIGH: Odds = [[3.0, 14.0], [2.0, 70.0], [2.0, 120.0]];
const SPRING_HIGH: Odds = [[5.0, 14.0], [12.0, 60.0], [25.0, 100.0]];

/// The narrowest any point's level ground is, in tiles: a tunnel winds up inside the rock under
/// it, a step off its middle and as wide as a way, wherever the plan is drawn in.
const LEAST: f64 = 10.0;

/// How wide the landing a bridge stands on is, in tiles; the longest water a bridge goes over;
/// and into how many parts a leg of the shore is told to look for where one may stand.
const LANDS_ON: f64 = LEAST;
pub(crate) const SPANS: f64 = 60.0;
const ALONG: usize = 4;
/// How far inside the coast the middle of such a landing lies, in tiles: on the edge itself, but
/// for as much as it takes to be on a tile of the land.
const LIP: f64 = 2.0;

/// How wide a landing is, in tiles: room for a den, and now and then for more. One is
/// drawn within the first two unless it is one of the [`BROAD`] share, drawn within
/// the last two.
const WIDE: [f64; 4] = [LEAST, 13.0, 17.0, 23.0];
const BROAD: f64 = 0.3;

/// How many narrow landings an island has besides those, and how wide one is.
const NOOKS: [f64; 2] = [2.0, 7.0];
const NOOK_WIDE: [f64; 2] = [LEAST, 12.0];

/// The share of a sheer island's landings that lie out by its shore, so that its cliffs
/// fall to the sea and to no wide beach, and how far inside it at the most, in tiles.
const COASTAL: f64 = 0.6;
const COAST: f64 = 28.0;

/// How many crags an island has, and how wide one is across from its middle to its
/// last stone, in tiles.
const CRAGS: Odds = [[0.0, 0.4], [0.8, 3.4], [11.0, 17.0]];
const CRAG_WIDE: Odds = [[LEAST, 12.0], [LEAST, 12.0], [14.0, 26.0]];

/// How many of an island's landings are drawn beside one before them, against an
/// ordinary island's, by how hollow its rock is; the most that ever are; and how far
/// off that one the middle of such a landing lies, in tiles.
const CROWDS: Odds = [[0.0, 0.3], [0.7, 1.3], [1.3, 1.3]];
const CROWD: f64 = 0.95;
/// The share of its landings that stand at a height of their own, whatever its area has
/// there, by how hollow its rock is: one low by a high one is in the rock under it.
const LOOSE: Odds = [[0.0, 0.1], [0.3, 0.5], [0.8, 1.0]];
const CROWDED: [f64; 2] = [4.0, 24.0];

/// How many springs an island has, and how wide the level ground about one is, in
/// tiles.
const SPRINGS: [f64; 2] = [1.0, 4.0];
const SPRING_WIDE: [f64; 2] = [LEAST, 12.0];

/// How much further than elsewhere the country slopes and the ledges jut, in the
/// values of their noises ([`crate::island::Cloud`]).
const SLOPES: Odds = [[-0.8; 2], [0.0; 2], [0.7; 2]];
const JUTS: Odds = [[-1.0; 2], [0.0; 2], [0.6; 2]];

/// A place of an island from its middle, in tiles, and the way from one island's to another's.
type At = (f64, f64);
pub(crate) type Way = (f64, f64);

/// A part of an island: where it lies and how wide it is, and how high the land there stands,
/// from nought to one.
#[derive(Clone, Copy)]
struct Area {
    x: f64,
    y: f64,
    wide: f64,
    up: f64,
}

/// An island as it is grown: its areas, the seed and the size they are bent by, and how much; and
/// where its middle lies among them and how far from that its furthest coast is.
#[derive(Clone)]
pub(crate) struct Plan {
    areas: Vec<Area>,
    seed: u64,
    over: f64,
    ragged: f64,
    middle: At,
    size: f64,
}

/// How much ground a line goes round, less than nought where it goes clockwise.
fn ground(line: &[At]) -> f64 {
    (0..line.len()).map(|k| (line[k], line[(k + 1) % line.len()])).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum::<f64>() / 2.0
}

/// The middle of the least circle about some places, near enough, and how far off it the furthest
/// lies: from the first of them, a step toward whichever is furthest, each shorter than the last.
pub(crate) fn about(places: &[At]) -> (At, f64) {
    let furthest = |(x, y): At| places.iter().map(|&(px, py)| ((px - x).span(py - y), (px, py))).fold((0.0, (x, y)), |most, next| if next.0 > most.0 { next } else { most });
    let middle = (2..400).fold(places[0], |(x, y), k| {
        let (_, (px, py)) = furthest((x, y));
        (x + (px - x) / k as f64, y + (py - y) / k as f64)
    });
    (middle, furthest(middle).0)
}

/// The coast of the largest land on a square of places, `deep` giving how far inside it each lies by
/// its row and its place there, and `at` where a place is, counted from the first in both: by the
/// squares between four of them, each cut where the land ends on its sides. It is counted
/// anticlockwise, and empty where there is no land.
pub(crate) fn coastline(deep: &[Vec<f64>], at: impl Fn(f64, f64) -> At) -> Vec<At> {
    // Each side of a square the coast goes over, by its lower corner and whether it goes up, and the
    // next it goes over.
    let mut next = std::collections::BTreeMap::new();
    for (j, i) in (0..deep.len() - 1).flat_map(|j| (0..deep[j].len() - 1).map(move |i| (j, i))) {
        let land = [(j, i), (j, i + 1), (j + 1, i + 1), (j + 1, i)].map(|(j, i)| deep[j][i] > 0.0);
        let sides = [(j, i, false), (j, i + 1, true), (j + 1, i, false), (j, i, true)];
        for k in (0..4).filter(|&k| land[k] && !land[(k + 1) % 4]) {
            let out = (1..4).map(|by| (k + 4 - by) % 4).find(|&k| !land[k] && land[(k + 1) % 4]).expect("one side out for each in");
            next.insert(sides[k], sides[out]);
        }
    }
    let cut = |(j, i, up): (usize, usize, bool)| {
        let (a, b) = (deep[j][i], if up { deep[j + 1][i] } else { deep[j][i + 1] });
        let on = a / (a - b);
        if up { at(i as f64, j as f64 + on) } else { at(i as f64 + on, j as f64) }
    };
    let mut largest: Vec<At> = Vec::new();
    while let Some((&first, _)) = next.iter().next() {
        let (mut line, mut side) = (Vec::new(), first);
        while let Some(on) = next.remove(&side) {
            line.push(cut(side));
            side = on;
        }
        if ground(&line).abs() > ground(&largest).abs() {
            largest = line;
        }
    }
    if ground(&largest) < 0.0 {
        largest.reverse();
    }
    largest
}

/// A line that closes on itself, told by places [`APART`] all along it.
pub(crate) fn evenly(line: &[At]) -> Vec<At> {
    let legs = || (0..line.len()).map(|k| (line[k], line[(k + 1) % line.len()])).map(|(a, b)| (a, b, (a.0 - b.0).span(a.1 - b.1)));
    let round: f64 = legs().map(|(.., far)| far).sum();
    let count = (round / APART).round() as usize;
    let (mut told, mut gone) = (Vec::new(), 0.0);
    for (a, b, far) in legs() {
        while told.len() < count && told.len() as f64 * round / count as f64 <= gone + far {
            let on = ((told.len() as f64 * round / count as f64 - gone) / far.max(1e-9)).clamp(0.0, 1.0);
            told.push((a.0 + (b.0 - a.0) * on, a.1 + (b.1 - a.1) * on));
        }
        gone += far;
    }
    told
}

impl Plan {
    /// An island grown by `h`, a number from none to one for each channel, and its coast about its
    /// middle, one from there at its furthest.
    pub fn of(h: &impl Fn(u64) -> f64) -> (Self, Vec<At>) {
        let mut channel = draw::GROWN;
        let mut draw = || {
            channel += 1;
            h(channel)
        };
        let many = between(AREAS, draw()) as usize;
        let (ragged, strung, even, on, curl) = (between(RAGGED, draw()), draw(), between(EVEN, draw()), between(ON, draw()), CURLS * (2.0 * draw() - 1.0));
        let mut areas = vec![Area { x: 0.0, y: 0.0, wide: between([even, 1.0], draw()), up: draw() }];
        let mut bearing = 2.0 * PI * draw();
        while areas.len() < many {
            // On from the last, or off from any.
            let (goes, any, turned) = (draw() < strung, (draw() * areas.len() as f64) as usize, draw());
            let from = areas[if goes { areas.len() - 1 } else { any }];
            bearing = if goes { bearing + curl + VEERS * (2.0 * turned - 1.0) } else { 2.0 * PI * turned };
            let wide = between([even, 1.0], draw());
            let far = on * (from.wide + wide);
            areas.push(Area { x: from.x + far * bearing.cosine(), y: from.y + far * bearing.sine(), wide, up: draw() });
        }
        let ends: Vec<At> = areas.iter().flat_map(|a| [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)].map(|(x, y)| (a.x + a.wide * x, a.y + a.wide * y))).collect();
        let (middle, over) = about(&ends);
        let mut plan = Plan { areas, seed: seeded(h(draw::SEED)), over, ragged, middle, size: over };
        let at = |i: f64, j: f64| [(i, middle.0), (j, middle.1)].map(|(k, from)| from + over * OUT * (2.0 * k / ACROSS as f64 - 1.0)).into();
        let deep: Vec<Vec<f64>> = (0..=ACROSS).map(|j| (0..=ACROSS).map(|i| plan.inside(at(i as f64, j as f64))).collect()).collect();
        let coast = coastline(&deep, at);
        (plan.middle, plan.size) = about(&coast);
        let ((mx, my), size) = (plan.middle, plan.size);
        (plan, coast.into_iter().map(|(x, y)| ((x - mx) / size, (y - my) / size)).collect())
    }

    /// Where a place among the areas lies as they are asked about it: bent, so none of them is round.
    fn bent(&self, (x, y): At) -> At {
        let bend = |of: u64| self.ragged * BENT.iter().enumerate().map(|(k, (far, wide))| far * self.over * simplex_2d(x / self.over / wide, y / self.over / wide, self.seed ^ (draw::GROWN + 2 * k as u64 + of))).sum::<f64>();
        (x + bend(0), y + bend(1))
    }

    /// How far inside the land a place lies, by how wide that is, and less than nought off it. Every
    /// area lends to it by how far off it lies, so two that meet melt into one.
    fn inside(&self, at: At) -> f64 {
        let (x, y) = self.bent(at);
        let lent = self.areas.iter().map(|a| {
            let far = ((x - a.x) * (x - a.x) + (y - a.y) * (y - a.y)) / (a.wide * a.wide);
            1.0 / (far * far).max(1e-9)
        });
        1.0 - (1.0 / lent.sum::<f64>()).sqrt().sqrt()
    }

    /// How high a place stands by the areas about it, from nought to one, `at` being from the
    /// island's middle by how far its coast is: as the nearest does, and between two of them
    /// between the two.
    fn high(&self, at: At) -> f64 {
        let (x, y) = self.bent((self.middle.0 + self.size * at.0, self.middle.1 + self.size * at.1));
        let (whole, up) = self.areas.iter().fold((0.0, 0.0), |(whole, up), a| {
            let off = (((x - a.x) * (x - a.x) + (y - a.y) * (y - a.y)) / (a.wide * a.wide)).max(0.0025);
            let part = 1.0 / (off * off);
            (whole + part, up + part * a.up)
        });
        up / whole
    }
}

/// The seed an island's noises take, by its own draw.
fn seeded(draw: f64) -> u64 {
    (draw * u64::MAX as f64) as u64
}

pub(crate) fn between([low, high]: [f64; 2], share: f64) -> f64 {
    low + (high - low) * share
}

/// An island's finished outline: its shore from its middle, in tiles, and how far off that the
/// furthest of it lies, and what it was grown as. It is told with nothing solved.
pub(crate) struct Outline {
    plan: Plan,
    /// Where its middle lies in what it was grown as, and how large that is, in tiles.
    from: At,
    large: f64,
    pub shore: Vec<At>,
    wide: f64,
    /// The seed its island's noises take.
    pub seed: u64,
    /// Places all along that shore, on any of which the landing of a bridge may lie: on the edge
    /// itself, so its ground is all inland of the bridge and a cavern there is open to it. They
    /// are of the plan the ground is laid in, where the coast runs straight from place to place
    /// of the shore ([`strayed`]): off that, a strip of other ground stands before the landing.
    heads: Vec<At>,
}

impl Outline {
    /// The outline an island grown as `plan`, `large` tiles from its middle to its furthest coast,
    /// has come to: its `shore`, from a middle that lies `from` the first one, by how large it is.
    pub fn of(plan: Plan, from: At, large: f64, shore: Vec<At>) -> Self {
        let seed = plan.seed;
        let laid: Vec<At> = shore.iter().map(|&at| strayed(at, seed)).collect();
        let head = |k: usize| {
            let (a, b) = (laid[k / ALONG], laid[(k / ALONG + 1) % laid.len()]);
            let (dx, dy, on) = (b.0 - a.0, b.1 - a.1, (k % ALONG) as f64 / ALONG as f64);
            let far = dx.span(dy).max(1e-9);
            (a.0 + dx * on - dy / far * LIP, a.1 + dy * on + dx / far * LIP)
        };
        let heads = (0..shore.len() * ALONG).map(head).collect();
        let wide = shore.iter().map(|&(x, y)| x.span(y)).fold(0.0, f64::max);
        Outline { plan, from, large, shore, wide, seed, heads }
    }

    /// How high the ground stands there by what the island was grown as, from nought to one.
    fn high(&self, (x, y): At) -> f64 {
        self.plan.high((self.from.0 + x / self.large, self.from.1 + y / self.large))
    }

    /// The share of the way up its kind's heights a point there stands, by its own
    /// draw and the ground's.
    pub fn up(&self, at: At, share: f64) -> f64 {
        share + (self.high(at) - share) * FORMED
    }

    /// Where a landing for a bridge to the island the way `to` may lie: anywhere along the coast nearer
    /// the way there than any other of the `ways` a bridge may go, by as much as such a landing is
    /// wide and a way beside it, so no two of an island's ask for the same ground.
    fn toward<'a>(&'a self, to: Way, ways: &'a [Way]) -> impl Iterator<Item = At> + 'a {
        let unit = |(x, y): Way| (x / x.span(y), y / x.span(y));
        let (tx, ty) = unit(to);
        let others: Vec<At> = ways.iter().filter(|&&way| way != to).map(|&way| unit(way)).map(|(ox, oy)| (tx - ox, ty - oy)).map(|(dx, dy)| (dx / dx.span(dy), dy / dx.span(dy))).collect();
        self.heads.iter().copied().filter(move |&(x, y)| others.iter().all(|&(dx, dy)| x * dx + y * dy >= LANDS_ON + ASIDE / 2.0)).map(|at| unstrayed(at, self.seed))
    }
}

/// Where the landings of a bridge between two islands of a continent lie, each from its own
/// island's middle: where the water between them is the least, and none where that is more than one goes
/// over. The ways are those to each island a bridge may go to, and `to` and `from` are the one's middle from the
/// other's.
pub(crate) fn crossing(own: (&Outline, &[Way]), to: Way, other: (&Outline, &[Way]), from: Way) -> Option<[(f64, f64); 2]> {
    let there: Vec<(f64, f64)> = other.0.toward(from, other.1).collect();
    let mut best = (SPANS, None);
    for here in own.0.toward(to, own.1) {
        for &there in &there {
            let far = (there.0 + to.0 - here.0).span(there.1 + to.1 - here.1);
            if far < best.0 {
                best = (far, Some([here, there]));
            }
        }
    }
    best.1
}

/// The point of the cloud a bridge stands on, at `at`, `z` levels up.
pub(crate) fn landed((x, y): (f64, f64), z: f64) -> Point {
    Point { x, y, z, kind: Kind::Crossing, wide: LANDS_ON, wood: 0.0 }
}

/// What an island's cloud holds that is drawn to its character.
pub(crate) struct Composed {
    pub points: Vec<Point>,
    pub slopes: f64,
    pub juts: f64,
}

/// An island's cloud, drawn to `character` from `h`, a number from none to one for each
/// channel, inside its `outline`.
pub(crate) fn compose(character: &Character, h: &impl Fn(u64) -> f64, outline: &Outline, shaping: &Shaping) -> Composed {
    let Outline { shore, wide: across, .. } = outline;
    let [high, slopes, hollow, stony, juts] = character.leans;
    let area = ground(shore) / ROOMY;
    let room = ANY_SIZE + (1.0 - ANY_SIZE) * area.min(1.0);

    let mut channel = draw::POINTS;
    let mut draw = || {
        channel += 1;
        h(channel)
    };
    // The first of a few places drawn anywhere about the island, one as likely as
    // another, that lies as far inside the shore as it is `wide` and `suits` by how far;
    // where none does, the one furthest inside.
    let lies = |draw: &mut dyn FnMut() -> f64, wide: f64, suits: &dyn Fn(At, f64, f64) -> bool| -> At {
        let mut best = (f64::NEG_INFINITY, (0.0, 0.0));
        for _ in 0..TRIES {
            let (turn, out, chance) = (draw(), draw().sqrt(), draw());
            let (far, bearing) = (out * across, 2.0 * PI * turn);
            let (x, y) = (far * bearing.cosine(), far * bearing.sine());
            let at = (x, y);
            let inside = shored(shore, (x, y)).0;
            if inside >= wide && suits(at, inside, chance) {
                return at;
            }
            if inside > best.0 {
                best = (inside, at);
            }
        }
        best.1
    };
    // The same for one drawn off another, by how far from the middle that comes to be.
    let beside = |draw: &mut dyn FnMut() -> f64, wide: f64, by: &Point| -> At {
        for _ in 0..TRIES {
            let (angle, off) = (2.0 * PI * draw(), between(CROWDED, draw().sqrt()));
            let (x, y) = (by.x + off * angle.cosine(), by.y + off * angle.sine());
            if shored(shore, (x, y)).0 >= wide {
                return (x, y);
            }
        }
        (by.x, by.y)
    };
    let anywhere = |draw: &mut dyn FnMut() -> f64, wide: f64| lies(draw, wide, &|_, _, _| true);
    let point = |at: At, z: f64, kind: Kind, wide: f64| Point { x: at.0, y: at.1, z, kind, wide, wood: 0.0 };
    let stands = |at: At, share: f64, loose: bool| character.stands(if loose { share } else { outline.up(at, share) });

    let mut points = Vec::new();
    for _ in 0..drawn(SUMMITS, high, draw()) as usize {
        // Likelier the higher the ground stands there.
        let (share, wide) = (draw(), between(NOOK_WIDE, draw()));
        let at = lies(&mut draw, wide, &|at, _, chance| chance < outline.high(at));
        points.push(point(at, drawn(SUMMIT_HIGH, high, outline.up(at, share)), Kind::Landing, wide));
    }
    let crags = (drawn(CRAGS, stony, draw()) * room).round() as usize;
    let many = f64::from(shaping.landings) / 100.0;
    let crowd = (f64::from(shaping.crowding) / 100.0 * drawn(CROWDS, hollow, draw())).min(CROWD);
    let loose = drawn(LOOSE, hollow, draw());
    let landings = (many * ((between(PLACES, draw()) * room) as usize).saturating_sub(crags).max(LANDINGS) as f64).round() as usize;
    // One drawn beside another stands where it does in the plan alone: how high it
    // stands is drawn as any's is.
    let first = points.len();
    let placed = |draw: &mut dyn FnMut() -> f64, wide: f64, points: &[Point], alone: &dyn Fn(&mut dyn FnMut() -> f64) -> At| -> At {
        let (crowded, by) = (draw() < crowd, draw());
        match crowded && points.len() > first {
            true => beside(draw, wide, &points[first + (by * (points.len() - first) as f64) as usize]),
            false => alone(draw),
        }
    };
    for _ in 0..landings {
        let most = if draw() < COASTAL * -slopes { COAST } else { f64::INFINITY };
        let (share, loose, broad, wide) = (draw(), draw() < loose, draw(), draw());
        let wide = if broad < BROAD { between([WIDE[2], WIDE[3]], wide) } else { between([WIDE[0], WIDE[1]], wide) };
        let at = placed(&mut draw, wide, &points, &|draw| lies(draw, wide, &|_, inside, _| inside <= most));
        points.push(point(at, stands(at, share, loose), Kind::Landing, wide));
    }
    // Each kind is drawn after the ones before, which stand where they would with none
    // of it.
    for _ in 0..(many * between(NOOKS, draw()) * room) as usize {
        let (share, loose, wide) = (draw(), draw() < loose, between(NOOK_WIDE, draw()));
        let at = placed(&mut draw, wide, &points, &|draw| anywhere(draw, wide));
        points.push(point(at, stands(at, share, loose), Kind::Landing, wide));
    }
    for _ in 0..crags {
        let (share, wide) = (draw(), drawn(CRAG_WIDE, stony, draw()));
        let at = anywhere(&mut draw, wide);
        points.push(point(at, stands(at, share, false), Kind::Crag, wide));
    }
    for _ in 0..between(SPRINGS, draw()) as usize {
        let (share, wide) = (draw(), between(SPRING_WIDE, draw()));
        let at = anywhere(&mut draw, wide);
        points.push(point(at, drawn(SPRING_HIGH, high, outline.up(at, share)), Kind::Spring, wide));
    }
    Composed { points, slopes: drawn(SLOPES, slopes, 0.0), juts: drawn(JUTS, juts, 0.0) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::island::character;

    /// Every cell for some way about, with the cells beside it.
    fn cells() -> impl Iterator<Item = CellId> {
        (-30..30).flat_map(|q| (-30..30).map(move |r| (q, r)))
    }

    /// No island shares its lead with one beside it, nor stands plain
    /// beside a plain one.
    #[test]
    fn no_two_beside_each_other_are_alike() {
        for (q, r) in cells() {
            let own = character((q, r), crate::WORLD_SEED);
            for (dq, dr) in crate::island::DIRECTIONS {
                let other = character((q + dq, r + dr), crate::WORLD_SEED);
                assert!(own.lead != other.lead, "({q}, {r}) and the one ({dq}, {dr}) off are both {:?}", own.lead);
            }
        }
    }

    /// Every lead comes with every other trait's ends.
    #[test]
    fn every_lead_comes_with_every_second() {
        let mut pairs: Vec<(End, End)> = Vec::new();
        for own in cells().map(|cell| character(cell, crate::WORLD_SEED)) {
            if let Some(pair) = own.lead.zip(own.second).filter(|pair| !pairs.contains(pair)) {
                pairs.push(pair);
            }
        }
        let leads = LEADS.iter().flatten().count();
        assert_eq!(pairs.len(), (leads - 1) * 2 * (TRAITS.len() - 1));
    }

    /// An island is one land, all of it within one of its middle, its shore counted anticlockwise.
    #[test]
    fn an_island_is_grown_whole() {
        for cell in cells().step_by(37) {
            let (_, coast) = Plan::of(&|channel| crate::island::drawn(cell, crate::WORLD_SEED, channel));
            assert!(ground(&coast) > 0.0, "the coast of {cell:?} is not anticlockwise");
            let far = coast.iter().map(|&(x, y)| x.span(y)).fold(0.0, f64::max);
            assert!((0.95..=1.001).contains(&far), "the coast of {cell:?} goes out to {far}");
        }
    }
}
