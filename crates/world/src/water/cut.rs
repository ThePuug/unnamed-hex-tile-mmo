//! Water's cut: the valley of each river, a channel along its course as
//! wide as its flow makes it, its water standing at the river's floor and
//! its bed cut [`depth`] below that, and walls rising from the bed at
//! water's slope in the rock they stand in to where they meet the ground.
//! The water fills its channel to the floor: out over the bed and up the
//! walls to where they climb to it, so it meets its banks at its own
//! height. Nothing is planed beside a river: its valley is what its
//! cutting down leaves.
//!
//! A cell of any level is its ground met by the valley of every river in
//! reach ([`carve`]). Water stands on a cell where a bed covers its centre
//! and is as wide as the cell, corner to corner, at the lowest such bed's
//! floor: the height its surface runs through, falling as the river does,
//! which a reader rounds for the level it stands at.

use std::collections::{BTreeMap, HashSet};

use super::geom::{cube_round, hex_offsets, project, CHILD_OFFSETS};
use super::{wall_slope, Params};
use crate::SQRT_3;

/// A trough edge the valley is read along: its ends' positions in tiles,
/// their floors, its flow and the width of the level its trough was
/// born at, whether it begins its river, and the edge its river runs on
/// along.
pub(super) struct Edge {
    pub(super) from: (f64, f64),
    pub(super) to: (f64, f64),
    pub(super) floors: (f64, f64),
    /// The graded profile at each end.
    pub(super) graded: (f64, f64),
    pub(super) flow: f64,
    /// The erodibility of the rock at the vertex the edge leaves.
    pub(super) erod: f64,
    /// The vertex the edge leaves, as an index of its level.
    pub(super) src: usize,
    /// The graded slope of the channel the edge leaves, in steps a tile.
    pub(super) fall: f64,
    /// The width of the level the edge is drawn at, which spaces its samples.
    pub(super) w: i64,
    /// How many troughs drain into the vertex the edge leaves: none at a
    /// river's head.
    pub(super) ins: u8,
    /// The edge leaving the vertex this one reaches, where its river runs
    /// on and that vertex's receiver is routed.
    pub(super) next: Option<Next>,
    /// Where its river leaves this course to join the river it runs to,
    /// set by the bake where it does.
    pub(super) merge: Option<Merge>,
}

/// A river joining the one it runs to: where its course comes into that
/// river's valley it leaves it and runs straight down the valley's wall to
/// that river's water, never further than a valley's wall reaches.
pub(super) struct Merge {
    /// How far along its edge's way it leaves it, in tiles.
    pub(super) cut: f64,
    /// Where its run ends, in world units a tile apart, and its floor
    /// there: the edge of the water it joins, at that water's floor.
    pub(super) to: (f64, f64),
    pub(super) floor: f64,
}

/// The edge a river runs on along: where it reaches, the floor there, and
/// its own flow, rock and fall.
pub(super) struct Next {
    pub(super) to: (f64, f64),
    pub(super) floor: f64,
    pub(super) graded: f64,
    pub(super) flow: f64,
    pub(super) erod: f64,
    pub(super) fall: f64,
}

/// An edge as a reader draws its river ([`Course`]).
pub(super) fn course_of(e: &Edge, p: &Params) -> Course {
    let mid = |a: (f64, f64), b: (f64, f64)| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    let (end, on) = e.next.as_ref().map_or((e.to, e.flow), |n| (mid(e.to, n.to), n.flow));
    Course { head: (e.ins == 0).then_some(e.from), ends: [mid(e.from, e.to), e.to, end], beds: [bed(e.flow, p), bed(on, p)], drawn: drawn_at(bed(e.flow, p)) }
}

/// A river's way out of a vertex, for a reader that draws it as a line: a
/// curve through positions in tiles, and the half width of its bed along
/// it, in tiles. The curve [`Way`] samples a bed along.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Course {
    /// Where its river begins, at a river's head: it runs straight from
    /// there to the curve's start.
    pub head: Option<(f64, f64)>,
    /// The curve's start, its control and its end: the quadratic from the
    /// first to the third, bent toward the second.
    pub ends: [(f64, f64); 3],
    /// Its bed's half width over the curve's first half, and over its
    /// second, where the river it runs into carries it on.
    pub beds: [f64; 2],
    /// The width of the level that draws its channel ([`drawn_at`]): the
    /// course its water runs along is that level's, and a finer level's
    /// course of the same river is only what it routes by.
    pub drawn: i64,
}

/// A position in tiles as world units a tile apart.
pub(super) fn world(q: f64, r: f64) -> (f64, f64) {
    (1.5 * q / SQRT_3, r + q / 2.0)
}

/// The half width of a trough's bed, in tiles: growing as the square root
/// of its flow, the way a channel's width grows with discharge, a tile and
/// a half at a trunk's.
pub fn bed(flow: f64, p: &Params) -> f64 {
    1.5 * (flow / p.catchment_full).max(0.0).sqrt()
}

/// How deep a river's water stands, in levels, its channel cut that far
/// below its floor: a level, and a level more for each two tiles of its
/// half width past the first.
pub fn depth(bed: f64) -> f64 {
    1.0 + ((bed - 1.0) / 2.0).max(0.0).floor()
}

/// The width of the level that draws a channel `bed` tiles in half width:
/// the finest whose steps are as long as the channel is wide, so the curve
/// it is drawn along bends no sharper than the river can. A finer level
/// routes the river but reads its channel and its water from that one.
pub(super) fn drawn_at(bed: f64) -> i64 {
    let mut w = 1;
    while (w as f64) < 2.0 * SQRT_3 * bed {
        w *= 3;
    }
    w
}

/// A bed's floor at the point of a stretch, from `from` on by `on`, nearest
/// a position, and how far that lies, taken `nearer` tiles shorter.
fn on_stretch(s: &Sample, from: (f64, f64), on: (f64, f64), (x, y): (f64, f64), nearer: f64) -> (f64, f64) {
    let (f, d) = project((x, y), from, (from.0 + on.0, from.1 + on.1));
    (s.floor + f * s.down, (d * SQRT_3 - nearer).max(0.0))
}

/// How far a position lies upstream of the start of a bed's stretch, in
/// tiles, less than nothing where it lies ahead of it: no distance at a
/// river's head, where its valley closes round its source, and every
/// distance from a stretch of no length, a way's last point, which the
/// stretch before it reaches.
fn back(s: &Sample, (x, y): (f64, f64)) -> f64 {
    if s.head {
        return f64::NEG_INFINITY;
    }
    let l = s.on.0.hypot(s.on.1);
    if l == 0.0 {
        return f64::INFINITY;
    }
    -((x - s.x) * s.on.0 + (y - s.y) * s.on.1) / l
}

/// A bed's valley at a position in world units a tile apart, each distance
/// to its stretch taken `nearer` tiles shorter: its channel, and the walls
/// rising from the bed at the rock's slope. A stretch's valley reaches the
/// ground beside it and downstream past its end, never upstream past its
/// start, but by `nearer` or at a river's head: a point stands on the
/// river beside it, which the stretch upstream reaches, never on a floor
/// downstream below a reach steeper than its valley climbs. It never
/// falls as either distance grows.
fn profile(s: &Sample, at: (f64, f64), nearer: f64) -> f64 {
    if back(s, at) > nearer.max(0.0) {
        return f64::INFINITY;
    }
    reach(s, at, nearer)
}

/// A bed's valley as [`profile`] draws it, whether or not it reaches the
/// position: no lower than it anywhere.
fn reach(s: &Sample, (x, y): (f64, f64), nearer: f64) -> f64 {
    let (floor, d) = on_stretch(s, (s.x, s.y), s.on, (x, y), nearer);
    floor - depth(s.bed) + s.slope * (d - s.bed).max(0.0)
}

/// The least [`profile`] over a disc `radius` tiles round a position: its
/// distance from the disc's nearest point, its floor wherever along the
/// stretch.
fn lowest_over(s: &Sample, at: (f64, f64), radius: f64) -> f64 {
    reach(s, at, radius) - s.down.abs()
}

/// A point of a trough's bed and the stretch of it to the next point,
/// which it stands for, so the channel runs unbroken however far apart
/// the points lie: its position in world units a tile apart,
/// its floor, its half width, the width of the level its trough was born
/// at and of the level it was read from, and how far from a cell that
/// level's rivers are read: past `near`, out to `far`, in tiles, from the
/// point.
#[derive(Clone, Copy)]
pub(super) struct Sample {
    x: f64,
    y: f64,
    /// The way to the next point of its bed.
    on: (f64, f64),
    /// Its floor, and how far that falls to the next point's along the
    /// stretch.
    floor: f64,
    down: f64,
    bed: f64,
    /// How far the river falls a tile along its course at grade, in steps.
    fall: f64,
    /// Its wall's slope: the rock's at its river vertex.
    slope: f64,
    /// Whether it begins its river: its valley closes round it upstream.
    head: bool,
    far: f64,
    /// Where it stands among its band's samples: the vertex its edge
    /// leaves, then how far along it; a tie between samples falls in this
    /// order.
    rank: (usize, u32),
}

/// What a stretch of a river carries: its flow, rock and fall.
#[derive(Clone, Copy)]
struct River {
    flow: f64,
    erod: f64,
    fall: f64,
}

/// The way an edge's river is drawn, in world units a tile apart: from the
/// edge's middle round the vertex it reaches to the next edge's middle, a
/// curve with that vertex its control, and from the edge's start where
/// its river begins there. Where it runs on no further, to the vertex.
/// So a river bends at its vertices rather than turning at them, and the
/// ways of rivers meeting join where their trunk's begins. Within half a
/// step of its vertices.
struct Way {
    /// The head's straight run, its length, and the curve's points by
    /// length along it, what a distance along the way is found by.
    head: Option<((f64, f64), f64)>,
    curve: Vec<((f64, f64), f64, f64)>,
    length: f64,
    ends: [(f64, f64); 3],
    floors: [f64; 4],
    rivers: [River; 2],
    /// Where it leaves its curve to join another river ([`Merge`]).
    run: Option<Run>,
}

/// The straight run a way ends on where its river joins another: how far
/// along the way it begins, its ends and the floor at each, its length,
/// and the river that runs it.
struct Run {
    cut: f64,
    ends: [(f64, f64); 2],
    floors: [f64; 2],
    length: f64,
    river: River,
}

impl Way {
    /// Points along the curve its length is measured by.
    const SPAN: usize = 16;

    fn of(e: &Edge) -> Self {
        let a = world(e.from.0, e.from.1);
        let b = world(e.to.0, e.to.1);
        let mid = |p: (f64, f64), q: (f64, f64)| ((p.0 + q.0) / 2.0, (p.1 + q.1) / 2.0);
        let m1 = mid(a, b);
        let own = River { flow: e.flow, erod: e.erod, fall: e.fall };
        let (m2, f2, on) = match &e.next {
            Some(n) => (mid(b, world(n.to.0, n.to.1)), (e.floors.1 + n.floor) / 2.0, River { flow: n.flow, erod: n.erod, fall: n.fall }),
            None => (b, e.floors.1, own),
        };
        let head = (e.ins == 0).then(|| (a, (m1.0 - a.0).hypot(m1.1 - a.1)));
        let start = head.map_or(0.0, |h| h.1);
        let mut curve = Vec::with_capacity(Self::SPAN + 1);
        let mut run = start;
        let mut last = m1;
        for k in 0..=Self::SPAN {
            let t = k as f64 / Self::SPAN as f64;
            let pt = quad(m1, b, m2, t);
            run += (pt.0 - last.0).hypot(pt.1 - last.1);
            curve.push((pt, t, run));
            last = pt;
        }
        // On a level floor its water runs on downstream, the way its
        // graded profile falls.
        let g2 = e.next.as_ref().map_or(e.graded.1, |n| (e.graded.1 + n.graded) / 2.0);
        let [g0, gm, g1, g2] = [e.graded.0, (e.graded.0 + e.graded.1) / 2.0, e.graded.1, g2].map(|g| FLAT_FALL * g);
        let mut way = Way {
            head,
            length: run,
            curve,
            ends: [m1, b, m2],
            floors: [e.floors.0 + g0, (e.floors.0 + e.floors.1) / 2.0 + gm, e.floors.1 + g1, f2 + g2],
            rivers: [own, on],
            run: None,
        };
        if let Some(merge) = &e.merge {
            let cut = merge.cut.clamp(0.0, way.length);
            let (from, (floor, river)) = way.at(cut);
            let length = (merge.to.0 - from.0).hypot(merge.to.1 - from.1);
            // It falls its whole drop over the run, however steep.
            let fall = if length > 0.0 { (floor - merge.floor).max(0.0) / length } else { river.fall };
            way.run = Some(Run { cut, ends: [from, merge.to], floors: [floor, merge.floor.min(floor)], length, river: River { fall, ..river } });
            way.length = cut + length;
        }
        way
    }

    /// The point `s` along the way, and its floor and river there.
    fn at(&self, s: f64) -> ((f64, f64), (f64, River)) {
        let lerp = |a: f64, b: f64, f: f64| a + (b - a) * f;
        if let Some(run) = self.run.as_ref().filter(|run| s > run.cut) {
            let f = if run.length > 0.0 { ((s - run.cut) / run.length).min(1.0) } else { 1.0 };
            let [a, b] = run.ends;
            return ((lerp(a.0, b.0, f), lerp(a.1, b.1, f)), (lerp(run.floors[0], run.floors[1], f), run.river));
        }
        if let Some((a, len)) = self.head {
            if s < len {
                let f = s / len;
                let [m1, ..] = self.ends;
                let pt = (lerp(a.0, m1.0, f), lerp(a.1, m1.1, f));
                let at = (lerp(self.floors[0], self.floors[1], f), self.rivers[0]);
                return (pt, at);
            }
        }
        let k = self.curve.partition_point(|c| c.2 < s).clamp(1, Self::SPAN);
        let ((_, t0, s0), (_, t1, s1)) = (self.curve[k - 1], self.curve[k]);
        let t = if s1 > s0 { lerp(t0, t1, ((s - s0) / (s1 - s0)).clamp(0.0, 1.0)) } else { t1 };
        let [m1, b, m2] = self.ends;
        let pt = quad(m1, b, m2, t);
        let at = if t <= 0.5 {
            let f = 2.0 * t;
            (lerp(self.floors[1], self.floors[2], f), self.rivers[0])
        } else {
            let f = 2.0 * t - 1.0;
            (lerp(self.floors[2], self.floors[3], f), self.rivers[1])
        };
        (pt, at)
    }
}

/// How far a river's floor stands above itself, in steps, for each step
/// of its graded profile: too little to draw, enough that water on a floor
/// its river holds level runs on downstream rather than by the lattice,
/// since the graded profile falls wherever the river runs.
const FLAT_FALL: f64 = 1e-6;

/// The quadratic from `a` to `c` with control `b` at `t` in [0, 1].
fn quad(a: (f64, f64), b: (f64, f64), c: (f64, f64), t: f64) -> (f64, f64) {
    let (u, v, w) = ((1.0 - t) * (1.0 - t), 2.0 * t * (1.0 - t), t * t);
    (u * a.0 + v * b.0 + w * c.0, u * a.1 + v * b.1 + w * c.1)
}

impl Sample {
    /// Its bed's half width, in tiles.
    pub(super) fn bed(&self) -> f64 {
        self.bed
    }
}

/// An edge's bed sampled along its way no more than `spacing` tiles apart,
/// first to last, read out to `far` tiles: a sample where its river leaves
/// its course to join another, so the turn is a sample's and no stretch
/// cuts across it.
pub(super) fn samples(e: &Edge, spacing: f64, far: f64, p: &Params) -> Vec<Sample> {
    let way = Way::of(e);
    let mut along: Vec<f64> = Vec::new();
    let mut span = |from: f64, to: f64| {
        let n = 1usize.max(((to - from) / spacing).ceil() as usize);
        along.extend((0..n).map(|s| from + s as f64 / n as f64 * (to - from)));
    };
    match way.run.as_ref().map(|run| run.cut).filter(|&cut| cut > 0.0 && cut < way.length) {
        Some(cut) => {
            span(0.0, cut);
            span(cut, way.length);
        }
        None => span(0.0, way.length),
    }
    along.push(way.length);
    let points: Vec<_> = along.into_iter().map(|s| way.at(s)).collect();
    points
        .iter()
        .enumerate()
        .map(|(s, &((x, y), (floor, river)))| {
            let (on, down) = points.get(s + 1).map_or(((0.0, 0.0), 0.0), |&((nx, ny), (next, _))| ((nx - x, ny - y), next - floor));
            Sample {
                x,
                y,
                on,
                floor,
                down,
                bed: bed(river.flow, p),
                fall: river.fall,
                slope: wall_slope(river.erod, p.wall),
                head: way.head.is_some() && s == 0,
                far,
                rank: (e.src, s as u32),
            }
        })
        .collect()
}

/// How far along its way an edge's river first stands in the valley of
/// the river it runs to, whose beds are `trunk`, in tiles: nothing where
/// it nowhere does. A point is in the valley where the valley's wall
/// stands below the river's floor at the edge of the river's own water:
/// it has no bank on that side.
pub(super) fn entering(e: &Edge, trunk: &[Sample], p: &Params) -> Option<f64> {
    let way = Way::of(e);
    let n = 1usize.max(way.length.ceil() as usize);
    let along = |i: usize| i as f64 / n as f64 * way.length;
    let inside = |s: f64| {
        let (at, (floor, river)) = way.at(s);
        let bed = bed(river.flow, p);
        let water = bed + depth(bed) / wall_slope(river.erod, p.wall);
        trunk.iter().any(|t| (t.x - at.0).hypot(t.y - at.1) <= t.far && profile(t, at, water) < floor)
    };
    (0..=n).map(along).find(|&s| inside(s))
}

/// The merge of an edge's river leaving its way `cut` tiles along it, or
/// at its end where that is nearer, into the river whose beds are `trunk`:
/// straight to the nearest edge of its water.
pub(super) fn merging(e: &Edge, cut: f64, trunk: &[Sample]) -> Merge {
    let way = Way::of(e);
    let cut = cut.min(way.length);
    let (at, (floor, _)) = way.at(cut);
    // Each bed's nearest point, how far that lies and how far its water
    // reaches from it.
    let nearest = |t: &Sample| {
        let (f, _) = project(at, (t.x, t.y), (t.x + t.on.0, t.y + t.on.1));
        let onto = (t.x + f * t.on.0, t.y + f * t.on.1);
        (f, onto, (at.0 - onto.0).hypot(at.1 - onto.1), t.bed + depth(t.bed) / t.slope)
    };
    let to_water = |t: &Sample| {
        let (.., away, water) = nearest(t);
        away - water
    };
    let Some(t) = trunk.iter().min_by(|a, b| to_water(a).total_cmp(&to_water(b))) else {
        return Merge { cut, to: at, floor };
    };
    let (f, onto, away, water) = nearest(t);
    let to = if away > water { (onto.0 + (at.0 - onto.0) * water / away, onto.1 + (at.1 - onto.1) * water / away) } else { at };
    Merge { cut, to, floor: (t.floor + f * t.down).min(floor) }
}

/// One level's rivers as a level `read` wide reads them: their beds
/// sampled no more than half a cell apart, each edge once however often it
/// is asked for, each sample held by the cell of the level it falls in, in
/// one order ([`Sample::rank`]), so a tie between samples falls the same
/// way in every process whatever was asked for first; and how far from a
/// cell they are read, in tiles. A reader takes the samples within its
/// reach, so a band holding rivers past a reader's reach reads as one
/// holding only those within it.
pub(super) struct Band {
    w: i64,
    far: f64,
    read: i64,
    cells: BTreeMap<(i64, i64), Bucket>,
    /// The edges sampled, by the vertex each leaves.
    sampled: HashSet<usize>,
}

/// The samples a cell of a band's level holds, and what bounds the valley
/// any of them stands over a disc: the cell's centre, how far its samples
/// and their stretches reach from it, and the least a valley can stand
/// ([`Bucket::lowest_over`]).
#[derive(Default)]
struct Bucket {
    samples: Vec<Sample>,
    centre: (f64, f64),
    /// How far its farthest sample lies from the centre, and the longest
    /// stretch one runs on.
    spread: f64,
    stretch: f64,
    /// The least any sample's valley stands at its bed, its floor fallen by
    /// its stretch's fall, the gentlest any climbs past its bed, and the
    /// widest bed.
    base: f64,
    climb: f64,
    bed: f64,
}

impl Bucket {
    /// Its centre and its bounds, read again from every sample it holds.
    fn bound(&mut self, centre: (f64, f64)) {
        self.centre = centre;
        let (mut spread, mut stretch, mut base, mut climb, mut bed) = (0.0f64, 0.0f64, f64::INFINITY, f64::INFINITY, 0.0f64);
        for s in &self.samples {
            spread = spread.max((s.x - centre.0).hypot(s.y - centre.1));
            stretch = stretch.max(s.on.0.hypot(s.on.1));
            // Its floor along the stretch is never below its own less the
            // whole fall, and its channel stands `depth` below that.
            base = base.min(s.floor - 2.0 * s.down.abs() - depth(s.bed));
            climb = climb.min(s.slope.max(0.0));
            bed = bed.max(s.bed);
        }
        (self.spread, self.stretch, self.base, self.climb, self.bed) = (spread, stretch, base, climb, bed);
    }

    /// No more than the least any of its samples' valleys stands over a
    /// disc `radius` tiles round `at`, [`lowest_over`]: past its bed a
    /// valley climbs at least at its channel's walls, and a
    /// sample's stretch lies no nearer the disc than the bucket's centre
    /// less its spread and the stretch.
    fn lowest_over(&self, at: (f64, f64), radius: f64) -> f64 {
        let d = ((at.0 - self.centre.0).hypot(at.1 - self.centre.1) - self.spread - self.stretch - radius).max(0.0);
        self.base + self.climb * (d - self.bed).max(0.0)
    }
}

impl Band {
    /// No beds yet, of a level `w` wide, read from a cell past `near`
    /// tiles and out to `far`, as the level `read` wide reads them.
    pub(super) fn empty(w: i64, far: f64, read: i64) -> Self {
        Band { w, far, read, cells: BTreeMap::new(), sampled: HashSet::new() }
    }

    /// The beds of `edges` the band does not hold yet sampled into it. An
    /// edge's samples are final once its level has routed its vertex, its
    /// receiver and the vertices round both, as [`trough_edges`] reads
    /// them.
    pub(super) fn add<'e>(&mut self, edges: impl IntoIterator<Item = &'e Edge>, p: &Params) {
        let (w, far, read) = (self.w, self.far, self.read);
        let wf = w as f64;
        let mut touched = Vec::new();
        for e in edges {
            if !self.sampled.insert(e.src) {
                continue;
            }
            // Sampled at half the width of the level it was routed on, or
            // for a finer reader at half the reader's, never closer than
            // two tiles.
            let spacing = if read >= e.w { 0.5 * e.w as f64 } else { (0.5 * read as f64).max(2.0).min(0.5 * e.w as f64) };
            for sample in samples(e, spacing, far, p) {
                let q = sample.x * 2.0 / SQRT_3;
                let r = sample.y - q / 2.0;
                let at = cube_round(q / wf, r / wf);
                touched.push(at);
                self.cells.entry(at).or_default().samples.push(sample);
            }
        }
        touched.sort_unstable();
        touched.dedup();
        for at in touched {
            if let Some(bucket) = self.cells.get_mut(&at) {
                bucket.samples.sort_by_key(|s| s.rank);
                bucket.bound(world((at.0 * w) as f64, (at.1 * w) as f64));
            }
        }
    }

    /// Every sample within `reach` tiles of a position in tiles, within its
    /// own reach of a disc `radius` tiles round it, whose valley can stand
    /// below `high` over the disc, with the least it can stand there
    /// ([`lowest_over`]), in place of what `out` held, in the order
    /// [`Band::within`] finds them: a cell whose every valley stands at or
    /// above `high` over the disc is passed by.
    pub(super) fn below(&self, q: f64, r: f64, reach: f64, radius: f64, high: f64, out: &mut Vec<(f64, Sample)>) {
        let wf = self.w as f64;
        let (ci, cj) = cube_round(q / wf, r / wf);
        let (x, y) = world(q, r);
        let k = (reach / (wf * SQRT_3 / 2.0)).ceil() as i64 + 1;
        out.clear();
        for (di, dj, _) in hex_offsets(k) {
            let Some(bucket) = self.cells.get(&(ci + di, cj + dj)) else { continue };
            // A margin past rounding: the bound is the least valley exactly.
            if bucket.lowest_over((x, y), radius) >= high + 1e-6 * (1.0 + high.abs()) {
                continue;
            }
            for s in &bucket.samples {
                let away = (s.x - x).hypot(s.y - y);
                if away > reach || away - radius > s.far {
                    continue;
                }
                let lowest = lowest_over(s, (x, y), radius);
                if lowest < high {
                    out.push((lowest, *s));
                }
            }
        }
    }

}

/// The water over a cell: the height its surface runs through, its bed's
/// floor there, how far its river falls a tile along its course, and the
/// way that course runs on from there, in world units a tile apart.
pub(super) type Wet = (f64, f64, (f64, f64));

/// A cell of any level as one network's beds carve it: how far they cut its
/// ground at its centre, the water a bed stands over it, and which of its
/// nine children stand under a bed's water.
pub(super) struct Carving {
    pub(super) cut: f64,
    pub(super) wet: Option<Wet>,
    pub(super) parts: u16,
}

/// The cell (i, j) of a level `w` wide, its centre's ground at `ground`,
/// carved by the beds of `low`, every bed that can stand below it: the
/// valley of each, its channel and its walls, at its lowest within half a
/// tile's step of the centre, met by the ground: the tile's own reach at
/// every level, so a cell stands where the tile at its centre does and a
/// coarser level moves no ground a finer one shares. Its water and its wet
/// children are read from `over`, every bed whose water can stand over a
/// point of the cell. Water stands over the cell itself where a bed is as
/// wide as it, so a brook lowers no wide cell to its floor; a child is wet
/// where a tile of it would be, however narrow the bed, so a river wet at
/// the tiles is wet at every level. Every level reads the same beds, so a
/// river lies where it lies at each of them.
pub(super) fn carve(low: &[Sample], over: &[Sample], w: i64, i: i64, j: i64, ground: f64) -> Carving {
    let (q, r) = ((i * w) as f64, (j * w) as f64);
    let at = world(q, r);
    let cut = low.iter().map(|s| profile(s, at, TILE_CORNER / 2.0)).fold(ground, f64::min) - ground;
    // The lowest water of a bed at least `least` in half width standing
    // within `nearer` of a position, upstream of no stretch by more than
    // `behind`.
    let stands = |q: f64, r: f64, least: f64, behind: f64, nearer: f64| {
        let at = world(q, r);
        over.iter()
            .filter(|s| s.bed >= least && back(s, at) <= behind)
            .filter_map(|s| {
                let (floor, d) = on_stretch(s, (s.x, s.y), s.on, at, nearer);
                (d <= s.bed + depth(s.bed) / s.slope).then(|| (floor, s.fall, s.on))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
    };
    let corner = w as f64 * TILE_CORNER;
    let wet = stands(q, r, corner, corner / 2.0, corner / 2.0);
    let parts = if w < 3 {
        0
    } else {
        let d = w / 3;
        // A tile's own reach, and as far as the child's tiles lie from its
        // centre: at a child one tile wide, the tile's rule exactly.
        let nearer = TILE_CORNER / 2.0 + (d - 1) as f64 * SQRT_3 / 2.0;
        CHILD_OFFSETS.iter().enumerate().fold(0, |wet, (k, &(oi, oj))| {
            match stands((i * w + oi * d) as f64, (j * w + oj * d) as f64, TILE_CORNER, TILE_CORNER / 2.0, nearer) {
                Some((surface, ..)) if (surface + 0.5).floor() > 0.0 => wet | 1 << k,
                _ => wet,
            }
        })
    };
    Carving { cut, wet, parts }
}

/// A tile's corner from its centre, in world units a tile apart: the
/// narrowest bed water stands in.
pub(super) const TILE_CORNER: f64 = 1.0 / SQRT_3;
