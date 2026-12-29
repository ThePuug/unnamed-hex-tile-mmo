//! What an island's cloud is drawn from.
//!
//! Drawn from one set of odds, every island is the same place arranged again. So
//! each is drawn to a **character** ([`Character`]): a form, which is its coast and
//! where on it the ground stands high, and most have a lead, one trait gone all the
//! way to an end of it, and a second trait that goes some of the way against it. What
//! is in neither lies near the middle, since a thing is remembered by what it has one
//! or two of and not by a little of all.
//!
//! **A character is the shape of the ground and nothing else.** What grows on it, how
//! wet it is and what it is coloured go by none of it, or two things that might each
//! differ would differ as one. Those are its biome's ([`crate::biome`]).
//!
//! **No two islands beside each other share a form, nor a lead.** The cells are parted
//! into lots no two neighbours are of one of, three for the forms and four for the
//! leads, and each lot draws from its own. A cell's lot of the one says nothing of its
//! lot of the other, so every form comes with every lead.
//!
//! A character sets odds and no more. Where a point falls and how high it stands may go by
//! the form's odds there, and many landings are drawn beside another in the plan, at
//! whatever height each has: what comes of that is the solver's ([`crate::island`]).
//!
//! A crossing is the one point that is put where it is ([`crossing`]): where the coasts of
//! two islands come nearest each other, which each of them works out alike from the seats
//! alone. Nothing else is drawn with regard to it.

use std::f64::consts::PI;

use common::exact::Exact;
use common::shaping::Shaping;

use crate::island::{draw, shored, strayed, unstrayed, Kind, Near, Point, ASIDE, ISLAND_CELL, STRAIT};
use crate::{smoothstep, CellId};

/// The shape of an island.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// As wide as its cell has room for, high and low anywhere.
    Whole,
    /// Small and round, highest at its middle.
    Dome,
    /// Cut off straight at one side and highest there, falling away from it.
    Tilted,
    /// Long and narrow, its back the highest.
    Ridge,
    /// High all round and low in the middle.
    Ring,
    /// Bent round one deep bay.
    Horns,
    /// Arms parted by deep bays, each at a height of its own.
    Arms,
}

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

/// The forms and the leads, a lot of each to a cell. A lead is what is seen of an
/// island; what one has little of, no caverns or no crags, is only ever a second. One
/// island in eight has no lead, or none would stand out.
const FORMS: [&[Form]; 3] = [&[Form::Ridge, Form::Arms], &[Form::Horns, Form::Dome, Form::Whole], &[Form::Tilted, Form::Ring]];
const LEADS: [[Option<End>; 2]; 4] = [[Some(Towering), Some(Hollow)], [Some(Low), Some(Overhung)], [Some(Sheer), Some(Strewn)], [Some(Sloping), None]];

/// How far toward its end the second trait goes, and either way at the most each that
/// is neither, where the lead goes the whole of it.
const SECOND: f64 = 0.7;
const ORDINARY: f64 = 0.2;

/// What an island is drawn to.
#[derive(Clone, Copy, Debug)]
pub struct Character {
    pub form: Form,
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
        let form = pick(FORMS[(cell.0 - cell.1).rem_euclid(3) as usize], h(draw::FORM));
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
        Character { form, lead, second, leans }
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

/// How far each harmonic of the shore's outline draws it in at the most,
/// as a share of its reach: the bays, two to five round the island.
const SWING: [f64; 4] = [0.03, 0.035, 0.02, 0.015];

/// How many points draw the shore.
const SHORE: usize = 60;

/// How far out a dome's shore lies, how far a ridge's lies to either side of its back,
/// and a tilted one's where it is cut off, as a share of the whole island's.
const SMALL: f64 = 0.7;
const NARROW: f64 = 0.46;
const CUT: f64 = 0.42;

/// How many bays part an island's arms, how much of the way in each comes, and how
/// far round to either side of its middle, in radians; and the one bay of its horns.
const PARTED: usize = 4;
const DEEP: [f64; 2] = [0.6, 0.8];
const WIDE_BAY: [f64; 2] = [0.26, 0.4];
const HORNED: (f64, f64) = (0.88, 0.7);

/// How far round from its turn the first arm begins, in arms, a bay's middle lying
/// anywhere in the half of one after that; and how far out the arms come to their
/// own heights.
const ARM: f64 = 0.25;
const HUB: f64 = 0.4;

/// How far a point's height goes by its form's where it lies, the rest being its own
/// draw's. How many places are drawn for one that suits.
const FORMED: f64 = 0.8;
const TRIES: usize = 60;

/// How many places an island of the whole of its cell has room for, fewest and most: a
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
/// The share of its landings that stand at a height of their own, whatever its form has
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

/// A place of an island: where it lies from the middle, in tiles, its bearing and how
/// far out that is, from nought at the middle to one at the shore.
#[derive(Clone, Copy)]
struct Lies {
    x: f64,
    y: f64,
    bearing: f64,
    out: f64,
}

/// An island as it is laid out: its form, which way that is turned, its bays, each
/// its bearing, how much of the way in it comes and how far to either side, and how high
/// the arm past each stands.
struct Plan {
    form: Form,
    turn: f64,
    bays: Vec<(f64, f64, f64)>,
    arms: Vec<f64>,
}

impl Plan {
    fn of(form: Form, h: &impl Fn(u64) -> f64) -> Self {
        let turn = 2.0 * PI * h(draw::TURN);
        let part = |k: usize| {
            let [about, deep, wide] = [0, 1, 2].map(|of| h(draw::PARTS + (4 * k + of) as u64));
            (turn + 2.0 * PI * (k as f64 + 0.5 * about) / PARTED as f64, between(DEEP, deep), between(WIDE_BAY, wide))
        };
        let bays = match form {
            Form::Horns => vec![(turn, HORNED.0, HORNED.1)],
            Form::Arms => (0..PARTED).map(part).collect(),
            _ => Vec::new(),
        };
        let arms = (0..PARTED).map(|k| h(draw::PARTS + (4 * k + 3) as u64)).collect();
        Plan { form, turn, bays, arms }
    }

    /// How far out its shore lies on a bearing, as a share of the whole island's.
    fn coast(&self, bearing: f64) -> f64 {
        let (along, across) = ((bearing - self.turn).cosine(), (bearing - self.turn).sine());
        let out = match self.form {
            Form::Dome => SMALL,
            Form::Ridge => 1.0 / along.span(across / NARROW),
            Form::Tilted if along > 0.0 => (CUT / along).min(1.0),
            _ => 1.0,
        };
        self.bays.iter().fold(out, |out, &(about, deep, wide)| {
            let off = ((bearing - about + PI).rem_euclid(2.0 * PI) - PI).abs();
            out * (1.0 - deep * smoothstep((wide - off) / wide + 0.35))
        })
    }

    /// How high a place lies by the form, from nought to one: none where the form says
    /// nothing of it.
    fn high(&self, Lies { bearing, out, .. }: Lies) -> Option<f64> {
        match self.form {
            Form::Whole => None,
            // The middle, where they meet, stands halfway.
            Form::Arms => {
                let arm = (((bearing - self.turn) / (2.0 * PI)).rem_euclid(1.0) * PARTED as f64 - ARM).rem_euclid(PARTED as f64);
                Some(0.5 + (self.arms[arm as usize % PARTED] - 0.5) * smoothstep(out / HUB))
            }
            Form::Dome => Some(1.0 - smoothstep(out)),
            Form::Tilted => Some(0.5 + 0.5 * out * (bearing - self.turn).cosine()),
            Form::Ridge => Some(1.0 - smoothstep((out - 0.25) / 0.7)),
            Form::Ring => Some(smoothstep((out - 0.45) / 0.3)),
            Form::Horns => Some(smoothstep(0.6 * out + 0.5 * (bearing - self.turn).sine().abs())),
        }
    }

    /// The share of the way up its kind's heights a point there stands, by its own
    /// draw and the form's.
    fn up(&self, at: Lies, share: f64) -> f64 {
        match self.high(at) {
            Some(high) => share + (high - share) * FORMED,
            None => share,
        }
    }
}

fn between([low, high]: [f64; 2], share: f64) -> f64 {
    low + (high - low) * share
}

/// An island's coast: how it is laid out, how far out its cell's own ground goes on each bearing
/// and the shore that is drawn there, from its seat, in tiles. It is told from its seat and those
/// beside it, so an island knows the coasts beside its own with nothing solved.
pub(crate) struct Outline {
    plan: Plan,
    whole: Vec<f64>,
    pub shore: Vec<(f64, f64)>,
    /// The seed its island's noises take.
    pub seed: u64,
    /// Places all along that shore, on any of which the landing of a bridge may lie: on the edge
    /// itself, so its ground is all inland of the bridge and a cavern there is open to it. They
    /// are of the plan the ground is laid in, where the coast runs straight from place to place
    /// of the shore ([`strayed`]): off that, a strip of other ground stands before the landing.
    heads: Vec<(f64, f64)>,
}

/// The bearings of the places that draw a shore.
fn bearings() -> impl Iterator<Item = f64> {
    (0..SHORE).map(|k| 2.0 * PI * k as f64 / SHORE as f64)
}

impl Outline {
    /// The coast of the island of `character` by `h`, a number from none to one for each channel,
    /// among the seats `near` it, with `bent` giving where a place lies for dividing the world.
    pub fn of(character: &Character, h: &impl Fn(u64) -> f64, near: &[Near], bent: &impl Fn(f64, f64) -> (f64, f64)) -> Self {
        let plan = Plan::of(character.form, h);
        let bays = [0, 1, 2, 3].map(|k| (SWING[k] * (0.4 + 0.6 * h(draw::BAY_DEEP + k as u64)), 2.0 * PI * h(draw::BAY_BEARS + k as u64)));
        // How far short of the line midway to the nearest seat a place lies.
        let short = |x: f64, y: f64| {
            let (x, y) = bent(x, y);
            near.iter().map(|n| n.x.span(n.y) / 2.0 - (x * n.x + y * n.y) / n.x.span(n.y)).fold(f64::INFINITY, f64::min)
        };
        // How far out the cell's own ground first ends that way: half a
        // strait short of the line, found by steps and then halved down.
        let edge = |angle: f64| {
            let land = |out: f64| short(out * angle.cosine(), out * angle.sine()) > STRAIT / 2.0;
            let Some(past) = (1..).map(|k| k as f64 * 4.0).find(|&out| !land(out) || out > 2.0 * ISLAND_CELL as f64) else { return 0.0 };
            let (mut low, mut high) = (past - 4.0, past);
            for _ in 0..8 {
                let mid = (low + high) / 2.0;
                if land(mid) { low = mid } else { high = mid }
            }
            low
        };
        let whole = |angle: f64| edge(angle) * (1.0 - bays.iter().enumerate().map(|(k, (swing, phase))| swing * (0.5 + 0.5 * ((k + 2) as f64 * angle + phase).cosine())).sum::<f64>());
        let whole: Vec<f64> = bearings().map(whole).collect();
        let shore: Vec<(f64, f64)> = bearings().zip(&whole).map(|(angle, whole)| (whole * plan.coast(angle) * angle.cosine(), whole * plan.coast(angle) * angle.sine())).collect();
        let seed = (h(draw::SEED) * u64::MAX as f64) as u64;
        let laid: Vec<(f64, f64)> = shore.iter().map(|&at| strayed(at, seed)).collect();
        let head = |k: usize| {
            let (a, b) = (laid[k / ALONG], laid[(k / ALONG + 1) % SHORE]);
            let (dx, dy, on) = (b.0 - a.0, b.1 - a.1, (k % ALONG) as f64 / ALONG as f64);
            let far = dx.span(dy).max(1e-9);
            (a.0 + dx * on - dy / far * LIP, a.1 + dy * on + dx / far * LIP)
        };
        let heads = (0..SHORE * ALONG).map(head).collect();
        Outline { plan, whole, shore, seed, heads }
    }

    /// How far up its form has a landing there, `share` being its own draw.
    pub fn up(&self, (x, y): (f64, f64), share: f64) -> f64 {
        self.plan.up(self.lies((x, y)), share)
    }

    /// Where a place of the island lies.
    fn lies(&self, (x, y): (f64, f64)) -> Lies {
        let bearing = y.angle(x).rem_euclid(2.0 * PI);
        let on = bearing / (2.0 * PI) * SHORE as f64;
        let (k, part) = (on as usize % SHORE, on.fract());
        let far = self.whole[k] + (self.whole[(k + 1) % SHORE] - self.whole[k]) * part;
        Lies { x, y, bearing, out: (x.span(y) / far / self.plan.coast(bearing)).min(1.0) }
    }

    /// Where a landing for a bridge to the seat `to` may lie: anywhere along the coast nearer the
    /// way there than the way to any other island of those `near`, by as much as such a landing is
    /// wide and a way beside it, so no two of an island's ask for the same ground.
    fn toward<'a>(&'a self, to: &'a Near, near: &'a [Near]) -> impl Iterator<Item = (f64, f64)> + 'a {
        let way = |n: &Near| (n.x / n.x.span(n.y), n.y / n.x.span(n.y));
        let (tx, ty) = way(to);
        let others: Vec<(f64, f64)> = near.iter().filter(|n| n.land && (n.x, n.y) != (to.x, to.y)).map(way).map(|(ox, oy)| (tx - ox, ty - oy)).map(|(dx, dy)| (dx / dx.span(dy), dy / dx.span(dy))).collect();
        self.heads.iter().copied().filter(move |&(x, y)| others.iter().all(|&(dx, dy)| x * dx + y * dy >= LANDS_ON + ASIDE / 2.0)).map(|at| unstrayed(at, self.seed))
    }
}

/// Where the landings of a bridge between two islands beside each other lie, each from its own
/// seat: where the water between them is the least, and none where that is more than one goes
/// over. `near` are the seats beside each, and `to` and `from` are the one's seat from the
/// other's.
pub(crate) fn crossing(own: (&Outline, &[Near]), to: &Near, other: (&Outline, &[Near]), from: &Near) -> Option<[(f64, f64); 2]> {
    let there: Vec<(f64, f64)> = other.0.toward(from, other.1).collect();
    let mut best = (SPANS, None);
    for here in own.0.toward(to, own.1) {
        for &there in &there {
            let far = (there.0 + to.x - here.0).span(there.1 + to.y - here.1);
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
    let Outline { plan, whole, shore, .. } = outline;
    let [high, slopes, hollow, stony, juts] = character.leans;
    let area = bearings().map(|angle| plan.coast(angle) * plan.coast(angle)).sum::<f64>() / SHORE as f64;
    let room = ANY_SIZE + (1.0 - ANY_SIZE) * area;

    let mut channel = draw::POINTS;
    let mut draw = || {
        channel += 1;
        h(channel)
    };
    // The first of a few places drawn anywhere on the cell's ground, one as likely as
    // another, that lies as far inside the shore as it is `wide` and `suits` by how far;
    // where none does, the one furthest inside.
    let lies = |draw: &mut dyn FnMut() -> f64, wide: f64, suits: &dyn Fn(Lies, f64, f64) -> bool| -> Lies {
        let mut best = (f64::NEG_INFINITY, Lies { x: 0.0, y: 0.0, bearing: 0.0, out: 0.0 });
        for _ in 0..TRIES {
            let (turn, out, chance) = (draw(), draw().sqrt(), draw());
            let (on, bearing) = (turn * SHORE as f64, 2.0 * PI * turn);
            let (k, part) = (on as usize % SHORE, on.fract());
            let far = out * (whole[k] + (whole[(k + 1) % SHORE] - whole[k]) * part);
            let (x, y) = (far * bearing.cosine(), far * bearing.sine());
            let at = Lies { x, y, bearing, out: (out / plan.coast(bearing)).min(1.0) };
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
    let beside = |draw: &mut dyn FnMut() -> f64, wide: f64, by: &Point| -> Lies {
        for _ in 0..TRIES {
            let (angle, off) = (2.0 * PI * draw(), between(CROWDED, draw().sqrt()));
            let (x, y) = (by.x + off * angle.cosine(), by.y + off * angle.sine());
            if shored(shore, (x, y)).0 >= wide {
                return outline.lies((x, y));
            }
        }
        Lies { x: by.x, y: by.y, bearing: 0.0, out: 0.0 }
    };
    let anywhere = |draw: &mut dyn FnMut() -> f64, wide: f64| lies(draw, wide, &|_, _, _| true);
    let point = |at: Lies, z: f64, kind: Kind, wide: f64| Point { x: at.x, y: at.y, z, kind, wide, wood: 0.0 };
    let stands = |at: Lies, share: f64, loose: bool| character.stands(if loose { share } else { plan.up(at, share) });

    let mut points = Vec::new();
    for _ in 0..drawn(SUMMITS, high, draw()) as usize {
        // Likelier the higher the form has the ground.
        let (share, wide) = (draw(), between(NOOK_WIDE, draw()));
        let at = lies(&mut draw, wide, &|at, _, chance| chance < plan.high(at).unwrap_or(1.0));
        points.push(point(at, drawn(SUMMIT_HIGH, high, plan.up(at, share)), Kind::Landing, wide));
    }
    let crags = (drawn(CRAGS, stony, draw()) * room).round() as usize;
    let many = f64::from(shaping.landings) / 100.0;
    let crowd = (f64::from(shaping.crowding) / 100.0 * drawn(CROWDS, hollow, draw())).min(CROWD);
    let loose = drawn(LOOSE, hollow, draw());
    let landings = (many * ((between(PLACES, draw()) * room) as usize).saturating_sub(crags).max(LANDINGS) as f64).round() as usize;
    // One drawn beside another stands where it does in the plan alone: how high it
    // stands is drawn as any's is.
    let first = points.len();
    let placed = |draw: &mut dyn FnMut() -> f64, wide: f64, points: &[Point], alone: &dyn Fn(&mut dyn FnMut() -> f64) -> Lies| -> Lies {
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
        points.push(point(at, drawn(SPRING_HIGH, high, plan.up(at, share)), Kind::Spring, wide));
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

    /// No island shares its form with one beside it, nor its lead, nor stands plain
    /// beside a plain one.
    #[test]
    fn no_two_beside_each_other_are_alike() {
        for (q, r) in cells() {
            let own = character((q, r), crate::WORLD_SEED);
            for (dq, dr) in crate::island::DIRECTIONS {
                let other = character((q + dq, r + dr), crate::WORLD_SEED);
                assert!(own.form != other.form && own.lead != other.lead, "({q}, {r}) and the one ({dq}, {dr}) off are both {:?} and {:?}", own.form, own.lead);
            }
        }
    }

    /// Every form comes with every lead, and each lead with every other trait's ends.
    #[test]
    fn every_form_comes_with_every_lead_and_second() {
        let mut met: Vec<(Form, Option<End>)> = Vec::new();
        let mut pairs: Vec<(End, End)> = Vec::new();
        for own in cells().map(|cell| character(cell, crate::WORLD_SEED)) {
            if !met.contains(&(own.form, own.lead)) {
                met.push((own.form, own.lead));
            }
            if let Some(pair) = own.lead.zip(own.second).filter(|pair| !pairs.contains(pair)) {
                pairs.push(pair);
            }
        }
        let leads = LEADS.iter().flatten().count();
        assert_eq!(met.len(), FORMS.iter().map(|lot| lot.len()).sum::<usize>() * leads);
        assert_eq!(pairs.len(), (leads - 1) * 2 * (TRAITS.len() - 1));
    }
}
