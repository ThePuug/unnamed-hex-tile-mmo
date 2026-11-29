//! One network: a landmass's rivers decided once, over the whole of it.
//!
//! The bake reads the ground on a lattice of cells [`GRAIN`] tiles wide
//! over the landmass and a margin of sea, floods it from the sea and its
//! edge, and gathers every vertex's water down the flood's way: a trough
//! is born where enough land drains, runs whole to its outlet, and is cut
//! toward its graded profile. What it keeps is the rivers, each trough's
//! edge with its floors and flow ([`Edge`]), and the level every
//! hollow fills to. The ground it routed over is let go.
//!
//! Every level's ground is carved from these same rivers
//! ([`super::carve`]), so a river lies where it lies at every level, and
//! what drains less land than a channel's head at the grain is no river
//! at any.

use std::collections::{BinaryHeap, HashMap};
use std::time::Instant;

use super::cut::{self, Course, Edge, Next, Sample};
use super::geom::{cube_round, facet, hex_offsets, pos3, vnbr, wander, xy};
use super::{drained, graded_slope, head_of, Bounds, Ground, Params, Point};
use crate::SQRT_3;

/// What a vertex's water draws its way by.
const WALK_SEED: u64 = 0x5761_6c6b_5f5f_5f5f; // "Walk____"

/// The width of the cells the rivers are routed on, in tiles.
pub const GRAIN: i64 = 27;

/// A vertex waiting in the flood, lowest first, earliest pushed first
/// among equals.
#[derive(PartialEq)]
struct Waiting(f64, u32, u32);

impl Eq for Waiting {}

impl Ord for Waiting {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        other.0.total_cmp(&self.0).then(other.1.cmp(&self.1))
    }
}

impl PartialOrd for Waiting {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// The lattice the bake routes on: cells `w` wide over a box of indices,
/// each with its centre and its two corners as vertices.
#[derive(Clone, Copy)]
struct Lattice {
    w: i64,
    lo: (i64, i64),
    n: (i64, i64),
}

impl Lattice {
    fn cells(&self) -> usize {
        (self.n.0 * self.n.1) as usize
    }

    fn idx(&self, i: i64, j: i64) -> Option<usize> {
        let (a, b) = (i - self.lo.0, j - self.lo.1);
        (a >= 0 && b >= 0 && a < self.n.0 && b < self.n.1).then(|| (a + b * self.n.0) as usize)
    }

    fn ij(&self, c: usize) -> (i64, i64) {
        (self.lo.0 + c as i64 % self.n.0, self.lo.1 + c as i64 / self.n.0)
    }

    /// A vertex's kind and cell.
    fn vertex(&self, v: usize) -> (u8, i64, i64) {
        let nn = self.cells();
        let (i, j) = self.ij(v % nn);
        ((v / nn) as u8, i, j)
    }

    fn vid(&self, t: u8, i: i64, j: i64) -> Option<usize> {
        self.idx(i, j).map(|c| t as usize * self.cells() + c)
    }

    /// A vertex's neighbour `k` on the fan graph, where the box holds it.
    fn nbr(&self, v: usize, k: usize) -> Option<usize> {
        let (t, i, j) = self.vertex(v);
        let (tt, a, b) = vnbr(t, i, j, k);
        self.vid(tt, a, b)
    }

    /// A vertex's position in thirds of a tile.
    fn pos3(&self, v: usize) -> (i64, i64) {
        let (t, i, j) = self.vertex(v);
        pos3(t, i, j, self.w)
    }

    fn xy(&self, v: usize) -> (f64, f64) {
        let (q3, r3) = self.pos3(v);
        xy(q3, r3)
    }

    /// A vertex's position in tiles.
    fn tiles(&self, v: usize) -> (f64, f64) {
        let (q3, r3) = self.pos3(v);
        (q3 as f64 / 3.0, r3 as f64 / 3.0)
    }
}

/// What a bake took and what it left, for whoever times one.
#[derive(Clone, Copy, Debug, Default)]
pub struct Baking {
    pub cells: usize,
    /// Seconds reading the ground, flooding and gathering it, and drawing
    /// the rivers from it.
    pub read: f64,
    pub routed: f64,
    pub drawn: f64,
    pub rivers: usize,
    pub flooded: usize,
}

/// A landmass's rivers.
pub struct Rivers {
    p: Params,
    at: Lattice,
    edges: Vec<Edge>,
    /// The edges leaving each of the grain's cells.
    leaving: HashMap<(i64, i64), Vec<u32>>,
    /// The level each flooded vertex's hollow fills to, the sea's over a
    /// bay.
    filled: HashMap<u32, f32>,
    pub baking: Baking,
}

impl Rivers {
    /// The rivers of the landmass under `bounds`, cells of the top's
    /// width over a box of indices: routed over the same box at the
    /// grain, on `ground`.
    pub fn new(ground: &impl Ground, (top, lo, hi): Bounds, p: Params) -> Self {
        let m = top / GRAIN;
        let at = Lattice { w: GRAIN, lo: (lo.0 * m, lo.1 * m), n: ((hi.0 - lo.0) * m, (hi.1 - lo.1) * m) };
        let (edges, filled, baking) = route(ground, at, &p);
        let mut leaving: HashMap<(i64, i64), Vec<u32>> = HashMap::new();
        for (k, e) in edges.iter().enumerate() {
            leaving.entry(cube_round(e.from.0 / GRAIN as f64, e.from.1 / GRAIN as f64)).or_default().push(k as u32);
        }
        Rivers { p, at, edges, leaving, filled, baking }
    }

    pub fn params(&self) -> Params {
        self.p
    }

    /// Whether the landmass reaches the tile (q, r): the box's outermost
    /// cells drain where the bake cannot see, and the landmass ends
    /// inside them.
    pub fn holds(&self, q: i64, r: i64) -> bool {
        let (i, j) = cube_round(q as f64 / GRAIN as f64, r as f64 / GRAIN as f64);
        self.at.idx(i - 1, j - 1).is_some() && self.at.idx(i + 1, j + 1).is_some()
    }

    /// Every river edge leaving a vertex within `radius` tiles of a tile.
    pub(super) fn near(&self, (q, r): (i64, i64), radius: f64) -> impl Iterator<Item = &Edge> {
        let (ci, cj) = cube_round(q as f64 / GRAIN as f64, r as f64 / GRAIN as f64);
        let rings = (radius / (GRAIN as f64 * SQRT_3 / 2.0)).ceil() as i64 + 1;
        hex_offsets(rings).into_iter().filter_map(move |(di, dj, _)| self.leaving.get(&(ci + di, cj + dj))).flatten().map(|&k| &self.edges[k as usize])
    }

    /// The level a vertex's hollow fills to over the tile (q, r), where
    /// one of the grain's vertices round it stands in one.
    pub fn lake(&self, q: i64, r: i64) -> Option<f64> {
        if self.filled.is_empty() {
            return None;
        }
        let (i, j) = cube_round(q as f64 / GRAIN as f64, r as f64 / GRAIN as f64);
        let centre = self.at.vid(0, i, j)?;
        std::iter::once(centre)
            .chain((0..6).filter_map(|k| self.at.nbr(centre, k)))
            .filter_map(|v| self.filled.get(&(v as u32)))
            .map(|&level| level as f64)
            .reduce(f64::max)
    }

    /// Every river edge leaving a vertex within `radius` tiles of a tile,
    /// its two ends each    /// Every river edge leaving a vertex within `radius` tiles of a tile,
    /// its two ends each as a position in tiles and the floor there: for
    /// a view that draws the network as it lies.
    pub fn lines(&self, at: (i64, i64), radius: i64) -> Vec<[(f64, f64, f64); 2]> {
        self.near(at, radius as f64).map(|e| [(e.from.0, e.from.1, e.floors.0), (e.to.0, e.to.1, e.floors.1)]).collect()
    }

    /// Every river edge leaving a vertex within `radius` tiles of a tile,
    /// as a probe reads it: where it leaves, its floor there, its bed's
    /// half width, its fall and its rock.
    pub fn beds(&self, at: (i64, i64), radius: i64) -> Vec<((f64, f64), f64, f64, f64, f64)> {
        self.near(at, radius as f64).map(|e| (e.from, e.floors.0, cut::bed(e.flow, &self.p), e.fall, e.erod)).collect()
    }

    /// The rivers leaving each cell of the level `w` wide at `at`: every
    /// river of the network whose vertex lies in the cell, the same at
    /// every level.
    pub fn courses(&self, w: i64, at: &[(i64, i64)]) -> Vec<Vec<Course>> {
        at.iter()
            .map(|&(i, j)| {
                let reach = (w / GRAIN).max(1);
                let (ci, cj) = cube_round((i * w) as f64 / GRAIN as f64, (j * w) as f64 / GRAIN as f64);
                hex_offsets(reach)
                    .into_iter()
                    .filter_map(|(di, dj, _)| self.leaving.get(&(ci + di, cj + dj)))
                    .flatten()
                    .map(|&k| &self.edges[k as usize])
                    .filter(|e| cube_round(e.from.0 / w as f64, e.from.1 / w as f64) == (i, j))
                    .map(|e| cut::course_of(e, &self.p))
                    .collect()
            })
            .collect()
    }
}

/// The ground read at every vertex of the lattice, on every thread: its
/// height at each, and its cell's rock, plate and sky at the centre.
struct Read {
    height: Vec<f32>,
    erod: Vec<f32>,
    rain: Vec<f32>,
    age: Vec<f32>,
    /// Whether a vertex stands on the ocean's plate.
    ocean: Vec<bool>,
}

fn read<G: Ground>(ground: &G, at: Lattice) -> Read {
    let nn = at.cells();
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let cells: Vec<usize> = (0..nn).collect();
    let chunk = nn.div_ceil(threads).max(1);
    let parts: Vec<Vec<([f32; 3], [bool; 3], Point)>> = std::thread::scope(|s| {
        let handles: Vec<_> = cells
            .chunks(chunk)
            .map(|part| {
                s.spawn(move || {
                    part.iter()
                        .map(|&c| {
                            let (i, j) = at.ij(c);
                            let centre = ground.at(i * at.w, j * at.w);
                            let mut height = [centre.height as f32; 3];
                            let mut ocean = [centre.ocean; 3];
                            for t in 1..3u8 {
                                let (q3, r3) = pos3(t, i, j, at.w);
                                let point = ground.at(q3 / 3, r3 / 3);
                                height[t as usize] = point.height as f32;
                                ocean[t as usize] = point.ocean;
                            }
                            (height, ocean, centre)
                        })
                        .collect()
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().expect("a reading thread")).collect()
    });
    let mut out = Read { height: vec![0.0; 3 * nn], erod: vec![1.0; nn], rain: vec![1.0; nn], age: vec![0.0; nn], ocean: vec![false; 3 * nn] };
    for (c, (height, ocean, centre)) in parts.into_iter().flatten().enumerate() {
        for t in 0..3 {
            out.height[t * nn + c] = height[t];
            out.ocean[t * nn + c] = ocean[t];
        }
        out.erod[c] = if centre.erodibility.is_nan() { 1.0 } else { centre.erodibility as f32 };
        out.rain[c] = centre.moisture as f32;
        out.age[c] = centre.age as f32;
    }
    out
}

/// The rivers of the lattice's ground and the level its hollows fill to.
fn route<G: Ground>(ground: &G, at: Lattice, p: &Params) -> (Vec<Edge>, HashMap<u32, f32>, Baking) {
    let started = Instant::now();
    let land = read(ground, at);
    let read_for = started.elapsed().as_secs_f64();
    let started = Instant::now();

    let nn = at.cells();
    let count = 3 * nn;
    const NONE: u32 = u32::MAX;
    let z = |v: usize| (land.height[v] as f64 + 0.5).floor();
    // A vertex's height in the flood's order: its level, flats broken by
    // the ground's own height there and then by its place.
    let e = |v: usize| {
        let (q3, r3) = at.pos3(v);
        z(v) + 1e-4 * land.height[v] as f64 + 1e-7 * (r3 as f64 / 3.0 + q3 as f64 / 6.0)
    };
    let sea = |v: usize| land.ocean[v] && z(v) < 0.0;
    let sink = |v: usize| sea(v) || (0..6).any(|k| at.nbr(v, k).is_none());

    // The flood.
    let mut rec = vec![NONE; count];
    let mut closed = vec![false; count];
    let mut filled: Vec<f64> = (0..count).map(e).collect();
    let mut order: Vec<u32> = Vec::with_capacity(count);
    let mut heap = BinaryHeap::new();
    let mut counter = 0u32;
    for v in 0..count {
        if sink(v) {
            closed[v] = true;
            heap.push(Waiting(filled[v], counter, v as u32));
            counter += 1;
        }
    }
    while let Some(Waiting(level, _, v)) = heap.pop() {
        let v = v as usize;
        order.push(v as u32);
        for k in 0..6 {
            let Some(u) = at.nbr(v, k) else { continue };
            if closed[u] {
                continue;
            }
            closed[u] = true;
            rec[u] = v as u32;
            // The sea stands at its level over the ground below it that
            // it reaches: a continent's beside the sea is a bay, flooded
            // to there, and such ground it cannot reach fills to its rim.
            let level = if sea(v) && z(u) < 0.0 { level.max(0.0) } else { level };
            filled[u] = filled[u].max(level);
            heap.push(Waiting(filled[u], counter, u as u32));
            counter += 1;
        }
    }
    drop(heap);
    drop(closed);
    let mut place = vec![NONE; count];
    for (k, &v) in order.iter().enumerate() {
        place[v as usize] = k as u32;
    }
    let around = |v: usize, nearer: bool| -> Vec<(f64, f64, f64, usize)> {
        let here = at.xy(v);
        (0..6)
            .filter_map(|k| at.nbr(v, k))
            .filter(|&u| !nearer || place[u] < place[v])
            .map(|u| {
                let there = at.xy(u);
                (there.0 - here.0, there.1 - here.1, filled[u] - filled[v], u)
            })
            .collect()
    };
    // Each vertex's water wanders: to a neighbour nearer the outlet in the
    // flood's order, drawn from its position weighted by how steeply the
    // filled ground falls to each, so on even ground two troughs that meet
    // are one. Water standing in closed ground leaves by the flood's way.
    for v in 0..count {
        if rec[v] == NONE {
            continue;
        }
        let (q3, r3) = at.pos3(v);
        if let Some(u) = wander(&around(v, true), crate::noise::hash_f64(q3, r3, WALK_SEED)) {
            rec[v] = u as u32;
        }
    }

    // Catchment, flow and troughs over the flood's order, upstream first: a
    // trough is born where the catchment reaches the head, and whatever a
    // trough drains into is a trough. Off a trough a vertex's water splits
    // between the two neighbours bracketing its downslope, both nearer the
    // outlet, so a slope drains in a spread.
    let mut acc: Vec<f64> = (0..count).map(|v| if v < nn { (at.w * at.w) as f64 } else { 0.0 }).collect();
    let mut flow: Vec<f64> = (0..count).map(|v| if v < nn { acc[v] * land.rain[v] as f64 } else { 0.0 }).collect();
    let mut trough = vec![false; count];
    for &v in order.iter().rev() {
        let v = v as usize;
        if rec[v] == NONE {
            continue;
        }
        let mut all = around(v, false);
        let split = facet(&mut all);
        let slope = split.map_or(0.0, |(.., fall)| fall * SQRT_3);
        trough[v] = trough[v] || acc[v] >= head_of(at.w, land.erod[v % nn] as f64, slope, p);
        let (mut one, mut two, mut share) = (rec[v] as usize, None, 1.0);
        if !trough[v] {
            if let Some((a, b, share_a, _)) = split {
                let ok_a = place[a] < place[v] && share_a > 1e-12;
                let ok_b = place[b] < place[v] && share_a < 1.0 - 1e-12;
                if ok_a && ok_b {
                    (one, two, share) = (a, Some(b), share_a);
                } else if ok_a {
                    one = a;
                } else if ok_b {
                    one = b;
                }
            }
        }
        let (gathered, run) = (acc[v], flow[v]);
        if trough[v] {
            trough[one] = true;
        }
        acc[one] += share * gathered;
        flow[one] += share * run;
        if let Some(two) = two {
            acc[two] += (1.0 - share) * gathered;
            flow[two] += (1.0 - share) * run;
        }
    }
    for v in 0..count {
        trough[v] = trough[v] && rec[v] != NONE;
    }

    // Each trough's room: how far its hillslopes run to the nearer divide,
    // on each side of its flow the farthest any vertex entering the troughs
    // within two steps lies from where it enters, the nearer side's.
    let mut entry = vec![NONE; count];
    for &v in &order {
        let v = v as usize;
        entry[v] = if trough[v] { v as u32 } else if rec[v] != NONE { entry[rec[v] as usize] } else { NONE };
    }
    let mut slope_len: HashMap<u32, [f32; 2]> = HashMap::new();
    for v in 0..count {
        let into = entry[v];
        if into == NONE || into as usize == v {
            continue;
        }
        let (here, enters) = (at.xy(v), at.xy(into as usize));
        let (gx, gy) = (here.0 - enters.0, here.1 - enters.1);
        let side = if rec[into as usize] != NONE {
            let on = at.xy(rec[into as usize] as usize);
            usize::from((on.0 - enters.0) * gy - (on.1 - enters.1) * gx < 0.0)
        } else {
            0
        };
        let far = (gx.hypot(gy) / SQRT_3) as f32;
        let held = slope_len.entry(into).or_default();
        held[side] = held[side].max(far);
    }
    drop(entry);
    let room = |v: usize| -> f64 {
        let mut best = slope_len.get(&(v as u32)).copied().unwrap_or_default();
        let mut take = |u: usize| {
            if let Some(held) = slope_len.get(&(u as u32)) {
                best = [best[0].max(held[0]), best[1].max(held[1])];
            }
        };
        for u in (0..6).filter_map(|k| at.nbr(v, k)) {
            take(u);
            for u2 in (0..6).filter_map(|k| at.nbr(u, k)) {
                take(u2);
            }
        }
        // A side no hillslope enters from is a side whose water reaches
        // the trough by another: its divide lies within a cell.
        let side = |far: f32| if far > 0.0 { far as f64 } else { at.w as f64 };
        side(best[0]).min(side(best[1]))
    };

    // Each vertex's graded profile, outlets first: the sea's level at the
    // sea, a lake's surface over closed ground, and up from its receiver by
    // its channel's graded slope over the way between. Land at the box's
    // edge drains where the bake cannot see: its profile is not known.
    let flooded = |v: usize| filled[v] > e(v);
    let mut graded = vec![f64::NAN; count];
    for &v in &order {
        let v = v as usize;
        graded[v] = if rec[v] == NONE {
            if sea(v) { 0.0 } else { f64::NAN }
        } else if flooded(v) {
            filled[v].max(0.0)
        } else {
            let r = rec[v] as usize;
            let (here, there) = (at.xy(v), at.xy(r));
            let tiles = (here.0 - there.0).hypot(here.1 - there.1) / SQRT_3;
            graded[r] + graded_slope(acc[v], land.erod[v % nn] as f64, p) * tiles
        };
    }
    // Floors, of the troughs alone: drainage's under each, toward its
    // graded profile and held to its room, never above the floors draining
    // into it, upstream first.
    let rooms: HashMap<u32, f64> = (0..count).filter(|&v| trough[v]).map(|v| (v as u32, room(v))).collect();
    let mut floor: HashMap<u32, f64> = rooms
        .iter()
        .map(|(&v, &room)| {
            let c = v as usize % nn;
            (v, drained(z(v as usize), graded[v as usize], land.age[c] as f64, land.erod[c] as f64, room, p))
        })
        .collect();
    let mut low: HashMap<u32, f64> = HashMap::new();
    for &v in order.iter().rev() {
        if !trough[v as usize] {
            continue;
        }
        let own = floor[&v].min(low.get(&v).copied().unwrap_or(f64::INFINITY));
        floor.insert(v, own);
        let into = low.entry(rec[v as usize]).or_insert(f64::INFINITY);
        *into = into.min(own);
    }
    // Each trough's floor again, outlets first, toward grade above the
    // floor its receiver was cut to: a river is cut down to what it runs
    // into, whatever lowered that, as far as its plate's age and its room
    // let it be.
    for &v in &order {
        let (Some(&own), Some(&below)) = (floor.get(&v), floor.get(&rec[v as usize])) else { continue };
        let (vu, r) = (v as usize, rec[v as usize] as usize);
        let c = vu % nn;
        let (here, there) = (at.xy(vu), at.xy(r));
        let tiles = (here.0 - there.0).hypot(here.1 - there.1) / SQRT_3;
        let grade = below + graded_slope(acc[vu], land.erod[c] as f64, p) * tiles;
        let regraded = drained(z(vu), grade, land.age[c] as f64, land.erod[c] as f64, rooms[&v], p);
        if regraded < own {
            floor.insert(v, regraded);
        }
    }
    // Where a river runs out, its floor is the ground's.
    let floor_at = |v: usize| floor.get(&(v as u32)).map_or(z(v), |f| (f + 0.5).floor());
    let routed_for = started.elapsed().as_secs_f64();
    let started = Instant::now();

    // The rivers: each trough's edge to its receiver.
    let runs = |v: usize| trough[v];
    let rock = |v: usize| land.erod[v % nn] as f64;
    let graded_at = |u: usize| if graded[u].is_nan() { floor_at(u).max(0.0) } else { graded[u].max(0.0) };
    let mut ins: HashMap<u32, u8> = HashMap::new();
    for v in (0..count).filter(|&v| runs(v)) {
        *ins.entry(rec[v]).or_default() += 1;
    }
    let mut edges: Vec<Edge> = (0..count)
        .filter(|&v| runs(v))
        .map(|v| {
            let to = rec[v] as usize;
            let next = runs(to).then(|| {
                let on = rec[to] as usize;
                Next {
                    to: at.tiles(on),
                    floor: floor_at(on).max(0.0),
                    graded: graded_at(on),
                    flow: flow[to],
                    erod: rock(to),
                    fall: graded_slope(acc[to], rock(to), p),
                }
            });
            Edge {
                from: at.tiles(v),
                to: at.tiles(to),
                // The sea is every river's base level: a floor running out
                // over the sea floor stands at the sea.
                floors: (floor_at(v).max(0.0), floor_at(to).max(0.0)),
                graded: (graded_at(v), graded_at(to)),
                flow: flow[v],
                erod: rock(v),
                src: v,
                fall: graded_slope(acc[v], rock(v), p),
                w: at.w,
                ins: ins.get(&(v as u32)).copied().unwrap_or(0),
                next,
                merge: None,
            }
        })
        .collect();
    // How rivers merge, outlets first. Of the rivers meeting at a vertex
    // the one carrying most runs on and the others join it: each leaves
    // its course where it first comes into that river's valley and runs
    // straight down to its water ([`cut::Merge`]), and the rest of its
    // course is no river's. What ran into a course
    // that is gone joins the river that course's did.
    let far = p.ring * GRAIN as f64;
    let leaving: HashMap<u32, u32> = edges.iter().enumerate().map(|(k, e)| (e.src as u32, k as u32)).collect();
    let mut entering: HashMap<u32, Vec<u32>> = HashMap::new();
    for (k, e) in edges.iter().enumerate() {
        entering.entry(rec[e.src]).or_default().push(k as u32);
    }
    let most = |edges: &[Edge], v: u32| {
        entering.get(&v).and_then(|ins| ins.iter().copied().max_by(|&a, &b| edges[a as usize].flow.total_cmp(&edges[b as usize].flow).then(b.cmp(&a))))
    };
    let apart = |a: (f64, f64), b: (f64, f64)| {
        let (a, b) = (cut::world(a.0, a.1), cut::world(b.0, b.1));
        (a.0 - b.0).hypot(a.1 - b.1)
    };
    let mut gone = vec![false; edges.len()];
    let mut joined = vec![NONE; edges.len()];
    let mut trunks: HashMap<u32, Vec<Sample>> = HashMap::new();
    for &m in &order {
        let (Some(ins), Some(&out)) = (entering.get(&m), leaving.get(&m)) else { continue };
        // The vertex whose river these join, and which of them is it.
        let (into, on) = if gone[out as usize] { (joined[out as usize], None) } else { (m, most(&edges, m)) };
        for &k in ins {
            if Some(k) == on || gone[k as usize] || edges[k as usize].merge.is_some() {
                continue;
            }
            let trunk = trunks.entry(into).or_insert_with(|| {
                // The river through the vertex, down it and up it, as far
                // as a valley is read from.
                let here = at.tiles(into as usize);
                let mut beds = Vec::new();
                let mut next = leaving.get(&into).copied();
                while let Some(k) = next.filter(|&k| !gone[k as usize]) {
                    beds.push(k);
                    let e = &edges[k as usize];
                    next = if apart(e.to, here) > far { None } else { leaving.get(&rec[e.src]).copied() };
                }
                let mut next = most(&edges, into);
                while let Some(k) = next.filter(|&k| !gone[k as usize]) {
                    beds.push(k);
                    let e = &edges[k as usize];
                    next = if apart(e.from, here) > far { None } else { most(&edges, e.src as u32) };
                }
                beds.into_iter().flat_map(|k| cut::samples(&edges[k as usize], 0.5 * GRAIN as f64, far, p)).collect()
            });
            // Up its course from the vertex, edge by edge while each
            // stands somewhere in the valley: it leaves where the
            // furthest up first does.
            let mut walked = vec![k];
            let mut leaves: Option<(usize, f64)> = None;
            while let Some(s) = cut::entering(&edges[walked[walked.len() - 1] as usize], trunk, p) {
                leaves = Some((walked.len() - 1, s));
                match most(&edges, edges[walked[walked.len() - 1] as usize].src as u32).filter(|&up| !gone[up as usize]) {
                    Some(up) => walked.push(up),
                    None => break,
                }
            }
            // What ran into a course that is gone joins from its end.
            let Some((last, s)) = leaves.or(gone[out as usize].then_some((0, f64::INFINITY))) else { continue };
            let merge = cut::merging(&edges[walked[last] as usize], s, trunk);
            edges[walked[last] as usize].merge = Some(merge);
            for &k in &walked[..last] {
                gone[k as usize] = true;
                joined[k as usize] = into;
            }
        }
    }
    let edges: Vec<Edge> = edges.into_iter().zip(gone).filter(|(_, gone)| !gone).map(|(e, _)| e).collect();
    // A hollow fills to its rim, and the river leaving it cuts the rim
    // down: its water stands no higher than the floor its outlet was cut
    // to, the sea's level where it opens on the sea, and ground the
    // lowered water no longer covers is dry.
    let mut spill: HashMap<u32, f64> = HashMap::new();
    let mut lakes: HashMap<u32, f32> = HashMap::new();
    for &v in &order {
        let v = v as usize;
        if rec[v] == NONE || !flooded(v) {
            continue;
        }
        let out = rec[v] as usize;
        let over = match spill.get(&(out as u32)) {
            Some(&over) => over,
            None if sea(out) => 0.0,
            None => floor_at(out),
        };
        spill.insert(v as u32, over);
        let surface = filled[v].max(0.0).min(over.max(0.0));
        if (surface + 0.5).floor() > z(v) {
            lakes.insert(v as u32, surface as f32);
        }
    }
    drop(spill);
    let baking = Baking { cells: nn, read: read_for, routed: routed_for, drawn: started.elapsed().as_secs_f64(), rivers: edges.len(), flooded: lakes.len() };
    (edges, lakes, baking)
}
