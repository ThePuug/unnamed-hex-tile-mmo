//! The far ground: an island's tiles as one mesh, thinned by how far
//! each part of it stands from the eye, with no lattice of wider cells.
//!
//! The tiles are parted into regions, each the tiles joined at one level:
//! the ground's where a tile is dry, and its water's where a river or a
//! lake stands over it, so water is regions of its own, drawn as water.
//! [`rank`] merges them once, the least first: a region goes into the one
//! beside it that costs least, and keeps that cost as its rank. Into one
//! a walk from it, the two become one plane, and the cost is how far
//! they then stand off it: the treads of a ramp go into each other at no
//! cost and are one slope, and a river's reaches one fall of water. Into
//! one a face from it, it is drawn on that one's plane, which stays as it
//! was, so a mesa keeps its level top; the cost is how far its own tiles
//! stand off that. Neither costs more than the region is wide. Ground
//! goes into ground alone, or a bank merged over its river would bury
//! it, and water into water a walk from it alone: a reach over a fall is
//! never sunk to the reach under it.
//!
//! [`Ranked::mesh`] then draws the ground for an eye: a region whose rank
//! is under the tolerance where it stands is drawn as the region it went
//! into, on that one's plane, each region left is a top within its
//! outline, and a wall stands down every stretch of outline with lower
//! ground across it. A corner of an outline stands where the corner rule
//! puts the tiles that meet there (`common::corner`), so regions a walk
//! apart meet as one slope, as the tiles are drawn, and a wall stands
//! only where the tiles have a face. The outline between two regions is
//! thinned once, the same from either side, so the two meet without a
//! gap, and the tolerance is a slope times the distance past where the
//! eye's own tiles end, so the one mesh is fine near the eye and coarse
//! far from it. The light runs over it as over the tiles: regions a walk
//! apart face one way at a corner they share, and walls that share an
//! upright edge look one way at every height of it
//! (`crate::surface::banded`). Round the tiles' edge the tolerance is
//! nothing, and there each tile is drawn as the tile mesh draws it, its
//! corners where a cliff bends them (`common::corner::Bend`): the two are
//! one surface where one hands over to the other. Past it they stand at the
//! hexagons', which from there is less than a pixel off. Nearer than that
//! nothing is drawn: the tiles stand there.

use std::cmp::Reverse;
use std::cell::RefCell;
use std::collections::{BTreeMap, BinaryHeap, HashMap};

use bevy::math::{Vec2, Vec3, Vec3Swizzles};
use common::corner::{Bends, CORNER_NEIGHBOURS};
use common::grid::{Ground, RISE};

use crate::summary::{summary_lattice, VX2, VZ2};
use crate::summary_mesh::cell_fan;
use crate::outline::{self, Outline};
use crate::surface::{banded, height_y, joined, own_corner_normal, own_corner_z, tile_walks, water_under, Band, Rock};

/// How many rings of the world's cells round a player's own hold land
/// within the far ground's reach: as far as the reach and an island's
/// own width past it, and a ring more for where in its cell the player
/// stands.
pub fn rings() -> u32 {
    let cell = (2 * world::island::ISLAND_CELL + 1) as f32;
    let reach = crate::summary::reach_wu() / (3f32.sqrt() * common::grid::HEX_RADIUS);
    ((reach + cell) / (0.75 * cell)).ceil() as u32 + 1
}

/// How far off the far ground is drawn, in tiles.
pub fn reach_tiles() -> i32 {
    (crate::summary::reach_wu() / (3f32.sqrt() * common::grid::HEX_RADIUS)) as i32
}

/// What lies across an edge at the rim of what is drawn: no region.
const VOID: u32 = u32::MAX;

/// What lies across an edge where the tiles past it are drawn each as
/// itself.
const FANNED: u32 = u32::MAX - 1;

/// A face of one band, square to itself.
const WHOLE: [Band; 1] = [Band { from: 0.0, to: 1.0, looks: [None; 2] }];

/// The level every tile under the sea is taken at, and every tile that is
/// not the island's: the sea is one plane over it, and its bed is not
/// drawn.
const SEABED: i32 = -1;

/// A tile corner: its hexagon's place in halves of a unit east and in half
/// rows south, whole numbers, so the tiles that share it name it alike.
type Corner = (i32, i32);

fn place(corner: Corner) -> Vec2 {
    Vec2::new(corner.0 as f32 * 0.5, corner.1 as f32 * (3f32.sqrt() / 2.0))
}

/// Where a tile's middle lies from the centre tile's.
fn spot(q: i32, r: i32) -> Vec2 {
    Vec2::new(1.5 * q as f32, 3f32.sqrt() * (r as f32 + q as f32 / 2.0))
}

/// How large a thing must be to be drawn at `at` for an eye at `eye`, in
/// world units: nothing out to `edge`, where the eye's own tiles end, and
/// `slope` of the way past it.
pub fn tolerance(eye: Vec2, slope: f32, edge: f32, at: Vec2) -> f32 {
    slope * (eye.distance(at) - edge).max(0.0)
}

/// The tiles within `radius` of a centre, parted into regions and the
/// regions ranked.
pub struct Ranked {
    radius: i32,
    /// Each tile's region, by [`Ranked::index`]; [`VOID`] past the radius.
    region: Vec<u32>,
    /// Each tile's own ground, none where it is not the island's.
    ground: Vec<Option<Ground>>,
    /// The river or lake over each tile, none where it is dry or under
    /// the sea.
    water: Vec<Option<Ground>>,
    /// Each region's level, its water's where it is water, and whether
    /// it is.
    level: Vec<i32>,
    wet: Vec<bool>,
    /// The region each went into, [`VOID`] for one that never did.
    parent: Vec<u32>,
    rank: Vec<f32>,
    /// Where each stands, the mean of its own tiles' centres, and how far
    /// the furthest of them lies from there.
    centre: Vec<Vec2>,
    extent: Vec<f32>,
    /// The plane through each region and all that went into it by a
    /// walk, after each that did: the plane's slopes east and south, in
    /// levels to a unit, and its level at the centre tile.
    planes: Vec<Vec<[f32; 3]>>,
    /// Whether each went into its parent by a walk, and if so which of
    /// the parent's planes was the first to hold it.
    walked: Vec<Option<u32>>,
    /// For each that went in by a face, the level it was sunk to: where
    /// its parent's plane stood at its own centre as it went.
    sunk: Vec<f32>,
}

/// What a plane is fitted to: the sums over tiles of their places, their
/// levels and the products of those.
#[derive(Clone, Copy, Default)]
struct Sums {
    n: f64,
    x: f64,
    y: f64,
    z: f64,
    xx: f64,
    xy: f64,
    yy: f64,
    xz: f64,
    yz: f64,
    zz: f64,
}

impl Sums {
    fn add(&mut self, x: f64, y: f64, z: f64) {
        *self = self.with(&Sums { n: 1.0, x, y, z, xx: x * x, xy: x * y, yy: y * y, xz: x * z, yz: y * z, zz: z * z });
    }

    fn with(&self, o: &Sums) -> Sums {
        Sums { n: self.n + o.n, x: self.x + o.x, y: self.y + o.y, z: self.z + o.z, xx: self.xx + o.xx, xy: self.xy + o.xy, yy: self.yy + o.yy, xz: self.xz + o.xz, yz: self.yz + o.yz, zz: self.zz + o.zz }
    }

    /// The plane nearest the tiles: along their one line where they lie
    /// on a line, and level where they are one.
    fn plane(&self) -> [f64; 3] {
        let (mx, my, mz) = (self.x / self.n, self.y / self.n, self.z / self.n);
        let (xx, xy, yy) = (self.xx - self.x * mx, self.xy - self.x * my, self.yy - self.y * my);
        let (xz, yz) = (self.xz - self.x * mz, self.yz - self.y * mz);
        let (det, spread) = (xx * yy - xy * xy, xx + yy);
        let (a, b) = if det > 1e-6 * spread * spread {
            ((xz * yy - yz * xy) / det, (yz * xx - xz * xy) / det)
        } else if spread > 1e-9 {
            (xz / spread, yz / spread)
        } else {
            (0.0, 0.0)
        };
        [a, b, mz - a * mx - b * my]
    }

    /// How far the tiles stand off a plane, in levels: the root of the
    /// mean of the squares.
    fn off(&self, [a, b, c]: [f64; 3]) -> f64 {
        let squares = self.zz - 2.0 * (a * self.xz + b * self.yz + c * self.z) + a * a * self.xx + 2.0 * a * b * self.xy + b * b * self.yy + 2.0 * c * (a * self.x + b * self.y) + c * c * self.n;
        (squares.max(0.0) / self.n).sqrt()
    }
}

/// A surface of the far ground as it is drawn, in the frame of the
/// centre tile.
#[derive(Default)]
pub struct Surface {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// How each vertex stands by a face: how far down it, none on a top
    /// and at a face's head to whole at its foot, then how high the face
    /// stands there, in world units.
    pub falls: Vec<[f32; 2]>,
    /// The tops' triangles, and the faces' apart from them.
    pub indices: Vec<u32>,
    pub faces: Vec<u32>,
}

/// The far ground drawn for an eye: its ground, its rivers and lakes, how
/// many regions the two draw, and how far over its own height the ground of
/// each tile asked of is drawn, in world units: nothing wherever the tile
/// is drawn as itself.
#[derive(Default)]
pub struct Relief {
    pub ground: Surface,
    pub water: Surface,
    pub regions: usize,
    pub raised: Vec<f32>,
}

fn hex_distance(q: i32, r: i32) -> i32 {
    q.abs().max(r.abs()).max((q + r).abs())
}

/// Parts the tiles within `radius` of the centre, read by `tile_at` at
/// their place from it, into regions, and ranks every region by merging
/// them, the least costly first. A tile is its ground and the water over
/// it; one `tile_at` has none for is sea.
pub fn rank(radius: i32, mut tile_at: impl FnMut(i32, i32) -> Option<(Ground, Option<Ground>)>) -> Ranked {
    let side = (2 * radius + 1) as usize;
    let index = |q: i32, r: i32| (q + radius) as usize * side + (r + radius) as usize;
    let inside = |q: i32, r: i32| hex_distance(q, r) <= radius;
    // Whether each tile is water, and the level it shows the sky.
    let mut tile_level = vec![(false, 0); side * side];
    let mut ground = vec![None; side * side];
    let mut water = vec![None; side * side];
    for q in -radius..=radius {
        for r in -radius..=radius {
            if inside(q, r) {
                let (i, tile) = (index(q, r), tile_at(q, r));
                ground[i] = tile.map(|(ground, _)| ground);
                // Water at nought is the sea's, the one plane.
                water[i] = tile.and_then(|(_, water)| water).filter(|water| water.z > 0);
                tile_level[i] = match water[i] {
                    Some(water) => (true, water.z),
                    None => (false, ground[i].map_or(SEABED, |ground| ground.z.max(SEABED))),
                };
            }
        }
    }

    let mut region = vec![VOID; side * side];
    let (mut level, mut wet, mut area, mut centre) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut sums: Vec<Sums> = Vec::new();
    let mut stack = Vec::new();
    for q in -radius..=radius {
        for r in -radius..=radius {
            if !inside(q, r) || region[index(q, r)] != VOID {
                continue;
            }
            let (id, shown) = (level.len() as u32, tile_level[index(q, r)]);
            let (mut count, mut sum, mut fitted) = (0u32, Vec2::ZERO, Sums::default());
            region[index(q, r)] = id;
            stack.push((q, r));
            while let Some((q, r)) = stack.pop() {
                count += 1;
                sum += spot(q, r);
                fitted.add(1.5 * q as f64, 3f64.sqrt() * (r as f64 + q as f64 / 2.0), shown.1 as f64);
                for [(dq, dr), _] in CORNER_NEIGHBOURS {
                    let (nq, nr) = (q + dq, r + dr);
                    if inside(nq, nr) && region[index(nq, nr)] == VOID && tile_level[index(nq, nr)] == shown {
                        region[index(nq, nr)] = id;
                        stack.push((nq, nr));
                    }
                }
            }
            wet.push(shown.0);
            level.push(shown.1);
            sums.push(fitted);
            area.push(count as f32);
            centre.push(sum / count as f32);
        }
    }

    // How many tile edges each region shares with each beside it, and how
    // many edges bound it in all.
    let count = level.len();
    let mut extent = vec![0f32; count];
    // And whether a walk joins the two.
    let mut beside: Vec<BTreeMap<u32, (u32, bool)>> = vec![BTreeMap::new(); count];
    let mut edges = vec![0f32; count];
    for q in -radius..=radius {
        for r in -radius..=radius {
            if !inside(q, r) {
                continue;
            }
            let own = region[index(q, r)];
            extent[own as usize] = extent[own as usize].max(spot(q, r).distance(centre[own as usize]));
            for [(dq, dr), _] in CORNER_NEIGHBOURS {
                let other = if inside(q + dq, r + dr) { region[index(q + dq, r + dr)] } else { VOID };
                if other != own {
                    edges[own as usize] += 1.0;
                    if other != VOID {
                        // Water and its bank are never a walk apart.
                        let walk = wet[own as usize] == wet[other as usize] && common::grid::walked(level[own as usize], level[other as usize]);
                        beside[own as usize].entry(other).or_insert((0, walk)).0 += 1;
                    }
                }
            }
        }
    }

    // A region's cost and the one it would go into: the one of its kind
    // beside it that costs least, the longer shared edge between two as
    // cheap. Nothing goes into the sea's bed, and water into none but
    // water a walk from it.
    let bed = |r: usize| level[r] == SEABED && !wet[r];
    let cost = |r: usize, sums: &[Sums], area: &[f32], edges: &[f32], beside: &[BTreeMap<u32, (u32, bool)>]| -> Option<(f32, u32)> {
        if bed(r) {
            return None;
        }
        let off = |n: u32, walk: bool| {
            let there = &sums[n as usize];
            let levels = if walk {
                let plane = sums[r].with(there).plane();
                sums[r].off(plane).max(there.off(plane))
            } else {
                sums[r].off(there.plane())
            };
            levels as f32 * RISE
        };
        let (off, _, into) = beside[r].iter().filter(|&(&n, &(_, walk))| !bed(n as usize) && wet[n as usize] == wet[r] && (walk || !wet[r])).map(|(&n, &(shared, walk))| (off(n, walk), Reverse(shared), n)).min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))?;
        let width = 4.0 * area[r] / edges[r] * 3f32.sqrt();
        Some((off.min(width), into))
    };
    let mut parent = vec![VOID; count];
    let mut rank = vec![f32::INFINITY; count];
    let mut planes: Vec<Vec<[f32; 3]>> = vec![Vec::new(); count];
    let mut walked: Vec<Option<u32>> = vec![None; count];
    let mut sunk = vec![0f32; count];
    let mut version = vec![0u32; count];
    let mut queue = BinaryHeap::new();
    for r in 0..count {
        if let Some((cost, _)) = cost(r, &sums, &area, &edges, &beside) {
            queue.push(Reverse((cost.to_bits(), r as u32, 0u32)));
        }
    }
    while let Some(Reverse((queued, r, at))) = queue.pop() {
        let r = r as usize;
        if version[r] != at || parent[r] != VOID {
            continue;
        }
        let Some((paid, into)) = cost(r, &sums, &area, &edges, &beside) else { continue };
        // What it would go into has changed since it was queued, and it
        // costs more now: it waits its turn again.
        if paid > f32::from_bits(queued) * 1.01 + 1e-4 {
            queue.push(Reverse((paid.to_bits(), r as u32, at)));
            continue;
        }
        let n = into as usize;
        parent[r] = into;
        rank[r] = paid;
        let (shared, walk) = beside[r][&into];
        let [a, b, c] = sums[n].plane();
        sunk[r] = (a * centre[r].x as f64 + b * centre[r].y as f64 + c) as f32;
        if walk {
            sums[n] = sums[n].with(&sums[r]);
            walked[r] = Some(planes[n].len() as u32);
            planes[n].push(sums[n].plane().map(|part| part as f32));
        }
        edges[n] += edges[r] - 2.0 * shared as f32;
        area[n] += area[r];
        let gone = std::mem::take(&mut beside[r]);
        beside[n].remove(&(r as u32));
        // What a walk joined to it is a walk from what it went into only
        // where it went in by a walk: else its tiles stand on the other's
        // plane, a face from where they stood.
        for (&m, &(len, joined)) in gone.iter().filter(|(&m, _)| m != into) {
            beside[m as usize].remove(&(r as u32));
            for (a, b) in [(m as usize, into), (n, m)] {
                let held = beside[a].entry(b).or_insert((0, false));
                *held = (held.0 + len, held.1 || (joined && walk));
            }
        }
        for m in gone.keys().copied().chain([into]) {
            let m = m as usize;
            version[m] += 1;
            if let Some((cost, _)) = cost(m, &sums, &area, &edges, &beside) {
                queue.push(Reverse((cost.to_bits(), m as u32, version[m])));
            }
        }
    }
    Ranked { radius, region, ground, water, level, wet, parent, rank, centre, extent, planes, walked, sunk }
}

impl Ranked {
    fn index(&self, q: i32, r: i32) -> usize {
        (q + self.radius) as usize * (2 * self.radius + 1) as usize + (r + self.radius) as usize
    }

    pub fn regions(&self) -> usize {
        self.level.len()
    }

    /// The island's own ground at a tile, by its place from the centre:
    /// none where the tile is not the island's or lies past what was
    /// read.
    pub fn ground_at(&self, q: i32, r: i32) -> Option<Ground> {
        (hex_distance(q, r) <= self.radius).then(|| self.ground[self.index(q, r)]).flatten()
    }

    /// The ground and the water drawn for an eye at `eye`, in the frame
    /// of the centre tile. The eye's own tiles are drawn about it out to
    /// an edge: nothing is drawn nearer than `tiles.0`, where they stand
    /// over it; from there to `tiles.1`, the strip the edge moves in
    /// before this is drawn again, each tile is drawn as the tile mesh
    /// draws it; and past that nothing smaller than `slope` times its
    /// distance beyond is kept. The sea's bed is not drawn, nor the
    /// ground under a river or a lake. `bends` is where a tile's corners
    /// stand off its hexagon's, asked of the strip's alone. `standing` are
    /// the tiles of the island something stands on, which are told how
    /// their ground is drawn ([`Relief::raised`]).
    pub fn mesh(&self, eye: Vec2, slope: f32, tiles: (f32, f32), bends: &dyn Fn(i32, i32) -> Bends, standing: &[(i32, i32)]) -> Relief {
        let count = self.level.len();
        let past = |p: Vec2| (eye.distance(p) - tiles.1).max(0.0);
        // The region each is drawn as: itself where its rank stands over
        // the tolerance at the nearest it comes, and wherever that is
        // nothing, else what the one it went into is drawn as.
        let kept = |r: usize| {
            let tolerance = slope * (past(self.centre[r]) - self.extent[r]).max(0.0);
            self.parent[r] == VOID || tolerance <= 0.0 || self.rank[r] > tolerance
        };
        let mut drawn = vec![VOID; count];
        for r in 0..count {
            let mut chain = vec![r];
            while drawn[*chain.last().expect("a chain has its first")] == VOID && !kept(*chain.last().expect("a chain has its first")) {
                chain.push(self.parent[*chain.last().expect("a chain has its first")] as usize);
            }
            let last = *chain.last().expect("a chain has its first");
            let end = if drawn[last] == VOID { last as u32 } else { drawn[last] };
            for link in chain {
                drawn[link] = end;
            }
        }
        let radius = self.radius;
        let inside = |q: i32, r: i32| hex_distance(q, r) <= radius;
        // What each tile is drawn as: nothing under the eye's own tiles,
        // itself round their edge, and past it its region.
        let mut shown = vec![VOID; self.region.len()];
        for q in -radius..=radius {
            for r in -radius..=radius {
                if inside(q, r) {
                    let far = eye.distance(spot(q, r));
                    shown[self.index(q, r)] = if far < tiles.0 { VOID } else if far < tiles.1 { FANNED } else { drawn[self.region[self.index(q, r)] as usize] };
                }
            }
        }
        let at = |q: i32, r: i32| if inside(q, r) { shown[self.index(q, r)] } else { VOID };

        // Every edge with another region across it, by the region it
        // bounds: from its first corner, its second and what lies across.
        let mut bounds: BTreeMap<u32, BTreeMap<Corner, (Corner, u32)>> = BTreeMap::new();
        for q in -radius..=radius {
            for r in -radius..=radius {
                let own = at(q, r);
                if own == VOID || own == FANNED {
                    continue;
                }
                for i in 0..6 {
                    let (dq, dr) = CORNER_NEIGHBOURS[i][0];
                    let other = at(q + dq, r + dr);
                    if other != own {
                        let corner = |k: usize| (3 * q + VX2[k], 2 * r + q + VZ2[k]);
                        bounds.entry(own).or_default().insert(corner(i), (corner((i + 1) % 6), other));
                    }
                }
            }
        }

        // The surface each region's tiles are drawn on where it is not
        // drawn as itself. A region kept draws what went into it by a
        // walk on the plane through them all; what went into a region by
        // a walk lies on that region's surface, and what went in by a
        // face lies level: where it was sunk to as it went into a region
        // kept, else where that region's own surface stands at its
        // centre.
        let mut held: Vec<Option<usize>> = vec![None; count];
        for r in (0..count).filter(|&r| !kept(r)) {
            if let Some(plane) = self.walked[r] {
                let into = &mut held[self.parent[r] as usize];
                *into = Some(into.map_or(plane as usize, |held| held.max(plane as usize)));
            }
        }
        let mut surface: Vec<Option<[f32; 3]>> = vec![None; count];
        for r in 0..count {
            let mut chain = vec![r];
            while let Some(&last) = chain.last().filter(|&&last| surface[last].is_none() && !kept(last)) {
                chain.push(self.parent[last] as usize);
            }
            let top = chain.pop().expect("a chain has its first");
            let mut on = surface[top].unwrap_or_else(|| held[top].map_or([0.0, 0.0, self.level[top] as f32], |plane| self.planes[top][plane]));
            surface[top] = Some(on);
            for link in chain.into_iter().rev() {
                if self.walked[link].is_none() {
                    let level = if kept(self.parent[link] as usize) { self.sunk[link] } else { on[0] * self.centre[link].x + on[1] * self.centre[link].y + on[2] };
                    on = [0.0, 0.0, level];
                }
                surface[link] = Some(on);
            }
        }
        // Whether a tile is drawn where it stands: round the tiles' edge,
        // and where its region is drawn as itself. Else it is drawn on
        // its region's surface, at this level.
        let itself = |i: usize| shown[i] == VOID || shown[i] == FANNED || shown[i] == self.region[i];
        let lies = |q: i32, r: i32| {
            let [a, b, c] = surface[self.region[self.index(q, r)] as usize].expect("every region's surface is found");
            Ground::through((a * 1.5 * q as f32 + b * 3f32.sqrt() * (r as f32 + q as f32 / 2.0) + c) as f64)
        };
        // A tile's ground as it is drawn, the bed's under water, and the
        // water over it.
        let ground_of = |q: i32, r: i32| -> Option<Ground> {
            if !inside(q, r) {
                return None;
            }
            let i = self.index(q, r);
            let region = self.region[i] as usize;
            Some(if self.wet[region] || shown[i] == VOID || shown[i] == FANNED {
                self.ground[i].unwrap_or(Ground::level(SEABED))
            } else if itself(i) {
                self.ground[i].filter(|ground| ground.z > SEABED).unwrap_or(Ground::level(self.level[region]))
            } else {
                lies(q, r)
            })
        };
        let water_of = |q: i32, r: i32| -> Option<Ground> {
            if !inside(q, r) {
                return None;
            }
            let i = self.index(q, r);
            self.water[i].map(|water| if itself(i) { water } else { lies(q, r) })
        };
        let wet = |(q, r): (i32, i32)| inside(q, r) && self.water[self.index(q, r)].is_some();
        // Whether a tile has a top drawn: land, or water.
        let draws = |(q, r): (i32, i32)| inside(q, r) && (self.water[self.index(q, r)].is_some() || self.ground[self.index(q, r)].is_some_and(|ground| ground.z > SEABED));

        // The three tiles that meet at a corner.
        let about = |corner: Corner| -> [(i32, i32); 3] {
            let (q, r, i) = (0..6)
                .find_map(|i| {
                    let (x, z) = (corner.0 - VX2[i], corner.1 - VZ2[i]);
                    (x.rem_euclid(3) == 0 && (z - x / 3).rem_euclid(2) == 0).then(|| (x / 3, (z - x / 3) / 2, i))
                })
                .expect("a corner is some tile's");
            let [a, b] = CORNER_NEIGHBOURS[i];
            [(q, r), (q + a.0, r + a.1), (q + b.0, r + b.1)]
        };
        // Where a corner stands: bent, where a tile drawn as itself meets
        // there, as the tiles' own mesh has it.
        let bent: RefCell<HashMap<Corner, Vec2>> = RefCell::default();
        let place = |corner: Corner| -> Vec2 {
            let tiles = about(corner);
            if !tiles.iter().any(|&(q, r)| at(q, r) == FANNED) {
                return place(corner);
            }
            *bent.borrow_mut().entry(corner).or_insert_with(|| {
                // Told from one of its tiles, whichever asks.
                let (q, r) = *tiles.iter().min().expect("a corner has its tiles");
                let k = (0..6).find(|&k| (3 * q + VX2[k], 2 * r + q + VZ2[k]) == corner).expect("the corner is the tile's");
                spot(q, r) + outline::corners(bends(q, r))[k]
            })
        };
        // How high a tile's ground stands at one of its corners, and its
        // water: where the corner rule puts it among the three that meet
        // there, the water among what water they hold.
        let ground_y = |tile: (i32, i32), corner: Corner| -> f32 {
            let mut tiles = about(corner);
            let own = tiles.iter().position(|&other| other == tile).expect("the corner is the tile's");
            tiles.swap(0, own);
            let grounds = tiles.map(|(q, r)| ground_of(q, r));
            height_y(own_corner_z(grounds, tile_walks(grounds)).expect("the tile's own ground is there"))
        };
        let water_y = |tile: (i32, i32), corner: Corner| -> f32 {
            let mut tiles = about(corner);
            let own = tiles.iter().position(|&other| other == tile).expect("the corner is the tile's");
            tiles.swap(0, own);
            let waters = tiles.map(|(q, r)| water_of(q, r));
            height_y(water_under(own_corner_z(waters, tile_walks(waters)).expect("the tile's own water is there"), 0.0))
        };
        // What a tile shows the sky at a corner.
        let top_y = |tile: (i32, i32), corner: Corner| if wet(tile) { water_y(tile, corner) } else { ground_y(tile, corner) };
        // How high the rock of a tile stands at a corner: its ground, the
        // bed where water lies there, and no higher than that water where
        // it is drawn off its own level.
        let rock_y = |tile: (i32, i32), corner: Corner| if wet(tile) { ground_y(tile, corner).min(water_y(tile, corner)) } else { ground_y(tile, corner) };
        // Where a face from `over` stands down to at a corner it shares
        // with `under`: water falls to what that shows, and ground to its
        // rock.
        let foot_y = |over: (i32, i32), under: (i32, i32), corner: Corner| if wet(over) { top_y(under, corner) } else { rock_y(under, corner) };
        // The tile of a region at a corner of its outline.
        let of = |corner: Corner, region: u32| about(corner).into_iter().find(|&(q, r)| at(q, r) == region).expect("a region's corner is one of its tiles'");

        let raised = standing.iter().map(|&(q, r)| {
            let height = |ground: Option<Ground>| height_y(ground.expect("a tile of the island").above(0));
            height(ground_of(q, r)) - height(self.ground_at(q, r))
        });
        let mut out = Relief { regions: bounds.len(), raised: raised.collect(), ..Default::default() };
        let tolerance = |p: Vec2| tolerance(eye, slope, tiles.1, p);
        // Every outline thinned, and each stretch of one between two corners
        // kept: the way it goes from either, by that corner and the next
        // along the tiles' own edges, which name it alike from both sides.
        let mut rims: Vec<(u32, Vec<Vec<Corner>>)> = Vec::new();
        let mut walls: Vec<(u32, u32, Corner, Corner)> = Vec::new();
        let mut ways: HashMap<(Corner, Corner), Vec2> = HashMap::new();
        for (&own, edges) in &mut bounds {
            let mut loops: Vec<Vec<Corner>> = Vec::new();
            while let Some((&start, _)) = edges.iter().next() {
                // One outline, each corner with what lies across the edge
                // that leaves it.
                let mut outline: Vec<(Corner, u32)> = Vec::new();
                let mut corner = start;
                while let Some((next, other)) = edges.remove(&corner) {
                    outline.push((corner, other));
                    corner = next;
                }
                // It parts into stretches where what lies across changes.
                let n = outline.len();
                let joints: Vec<usize> = (0..n).filter(|&i| outline[i].1 != outline[(i + n - 1) % n].1).collect();
                let mut thinned: Vec<Corner> = Vec::new();
                let stretches: Vec<(usize, usize)> = if joints.is_empty() { vec![(0, n)] } else { (0..joints.len()).map(|j| (joints[j], (joints[(j + 1) % joints.len()] + n - joints[j] - 1) % n + 1)).collect() };
                for (from, len) in stretches {
                    let other = outline[from].1;
                    let mut corners: Vec<Corner> = (0..=len).map(|k| outline[(from + k) % n].0).collect();
                    if joints.is_empty() {
                        // A ring with one region across it starts where
                        // both sides agree: at its least corner.
                        let least = (0..len).min_by_key(|&k| corners[k]).expect("a ring has corners");
                        corners = (0..=len).map(|k| corners[(least + k) % len]).collect();
                    }
                    let kept = thin(&corners, &place, &tolerance);
                    for pair in kept.windows(2) {
                        let (a, b) = (corners[pair[0]], corners[pair[1]]);
                        let way = place(b) - place(a);
                        ways.insert((a, corners[pair[0] + 1]), way);
                        ways.insert((b, corners[pair[1] - 1]), -way);
                        // A tile drawn as itself stands its own faces, and
                        // those of the regions beside it.
                        if other != VOID && other != FANNED {
                            walls.push((own, other, a, b));
                        }
                    }
                    thinned.extend(kept[..kept.len() - 1].iter().map(|&k| corners[k]));
                }
                thinned.dedup();
                if thinned.len() >= 3 {
                    loops.push(thinned);
                }
            }
            if self.wet[own as usize] || self.level[own as usize] > SEABED {
                rims.push((own, loops));
            }
        }

        // The rock at a corner as it is drawn: each tile up to its ground,
        // a region's all as high as its outline stands there, and the faces
        // between, a tile's own side where one of the two is drawn as
        // itself, else the stretch of outline between their regions.
        let rock_at = |corner: Corner| {
            let tiles = about(corner);
            let faces = std::array::from_fn(|n| {
                let ((q, r), (nq, nr)) = (tiles[n], tiles[(n + 1) % 3]);
                if at(q, r) == FANNED || at(nq, nr) == FANNED {
                    return Outline::new(Vec2::ZERO, bends(q, r)).toward((nq - q, nr - r)).map(|side| side.out);
                }
                // The edge between the two, from this corner on: round the
                // tile its inside lies to the left.
                let k = (0..6).find(|&k| CORNER_NEIGHBOURS[k][0] == (nq - q, nr - r))?;
                let end = |k: usize| (3 * q + VX2[k % 6], 2 * r + q + VZ2[k % 6]);
                let round = if end(k) == corner { *ways.get(&(corner, end(k + 1)))? } else { -*ways.get(&(corner, end(k)))? };
                Vec2::new(round.y, -round.x).try_normalize()
            });
            let spans = tiles.map(|(q, r)| match at(q, r) {
                _ if !inside(q, r) => Vec::new(),
                VOID | FANNED => vec![(f32::NEG_INFINITY, rock_y((q, r), corner))],
                region => vec![(f32::NEG_INFINITY, rock_y(of(corner, region), corner))],
            });
            Rock { spans, faces }
        };
        // The bands of a face between two corners, its tops and its feet
        // there: water falls as one.
        let bands = |wet: bool, (a, b): (Corner, Corner), tops: (Vec3, Vec3), feet: (f32, f32)| -> Vec<Band> {
            if wet {
                return Vec::from(WHOLE);
            }
            banded([(&rock_at(a), feet.0.min(tops.0.y), tops.0.y), (&rock_at(b), feet.1.min(tops.1.y), tops.1.y)])
        };

        for &(own, other, a, b) in &walls {
            let top = |corner: Corner| place(corner).extend(top_y(of(corner, own), corner)).xzy();
            let foot = |corner: Corner| foot_y(of(corner, own), of(corner, other), corner);
            let (tops, feet) = ((top(a), top(b)), (foot(a), foot(b)));
            let wet = self.wet[own as usize];
            let into = if wet { &mut out.water } else { &mut out.ground };
            into.wall(tops.0, tops.1, feet, || bands(wet, (a, b), tops, feet));
        }

        // The regions' tops, and the way each region faces at each corner
        // of its own.
        let mut corners: Vec<(u32, Corner, usize)> = Vec::new();
        let mut facings: HashMap<(Corner, u32), Vec3> = HashMap::new();
        for (own, loops) in rims {
            let into = if self.wet[own as usize] { &mut out.water } else { &mut out.ground };
            let first = into.positions.len();
            let top = into.top(loops, |corner| place(corner).extend(top_y(of(corner, own), corner)).xzy());
            for (k, (corner, facing)) in top.into_iter().enumerate() {
                *facings.entry((corner, own)).or_default() += facing;
                corners.push((own, corner, first + k));
            }
        }
        // Regions a walk apart at a corner face one way there, the mean of
        // all the ground of theirs that meets it, so the light runs on from
        // one over the next; and where a tile drawn as itself is one of
        // those, they face the way it does.
        for (own, corner, vertex) in corners {
            let wet = self.wet[own as usize];
            let mut tiles = about(corner);
            let first = tiles.iter().position(|&(q, r)| at(q, r) == own).expect("a region's corner is one of its tiles'");
            tiles.rotate_left(first);
            let stands = tiles.map(|(q, r)| if wet { water_of(q, r) } else { ground_of(q, r) });
            let walks = tile_walks(stands);
            let [with_a, with_b] = joined(walks);
            let mut beside = vec![own];
            beside.extend([(with_a, tiles[1]), (with_b, tiles[2])].into_iter().filter(|&(with, _)| with).map(|(_, (q, r))| at(q, r)));
            beside.sort_unstable();
            beside.dedup();
            let facing = if !beside.contains(&FANNED) {
                beside.iter().filter_map(|&region| facings.get(&(corner, region)).filter(|_| self.wet[region as usize] == wet)).sum()
            } else if wet {
                Vec3::Y
            } else {
                let y = ground_y(tiles[0], corner);
                let centres = std::array::from_fn(|n| spot(tiles[n].0, tiles[n].1).extend(stands[n].map_or(y, |ground| height_y(ground.above(0)))).xzy());
                own_corner_normal(centres, walks, y)
            };
            let into = if wet { &mut out.water } else { &mut out.ground };
            into.normals[vertex] = facing.normalize_or(Vec3::Y).to_array();
        }

        // Round the tiles' edge, each tile as the tile mesh draws it: a
        // fan from its middle to its corners, and a face down each edge
        // to what stands lower across it.
        let lattice = summary_lattice(0);
        for q in -radius..=radius {
            for r in -radius..=radius {
                if at(q, r) != FANNED {
                    continue;
                }
                let (tile, i) = ((q, r), self.index(q, r));
                let corner = |k: usize| (3 * q + VX2[k], 2 * r + q + VZ2[k]);
                if let Some(water) = self.water[i] {
                    let rim = std::array::from_fn(|k| place(corner(k)).extend(water_y(tile, corner(k))).xzy());
                    out.water.fan(spot(q, r).extend(height_y(water_under(water.above(0), 0.0))).xzy(), Vec3::Y, rim, [Vec3::Y; 6]);
                } else if draws(tile) {
                    if let Some(fan) = cell_fan(&lattice, tile, bends(q, r), qrz::Qrz { q: 0, r: 0, z: 0 }, &ground_of) {
                        let rim = std::array::from_fn(|k| place(corner(k)).extend(fan.corner_y[k]).xzy());
                        out.ground.fan(fan.outline.middle.extend(fan.centre_y).xzy(), fan.centre_n, rim, fan.corner_n);
                    }
                }
                for k in 0..6 {
                    let (dq, dr) = CORNER_NEIGHBOURS[k][0];
                    let (beside, a, b) = ((q + dq, r + dr), corner(k), corner((k + 1) % 6));
                    if !inside(beside.0, beside.1) {
                        continue;
                    }
                    let mut face = |over: (i32, i32), under: (i32, i32), a: Corner, b: Corner| {
                        if draws(over) {
                            let top = |corner: Corner| place(corner).extend(top_y(over, corner)).xzy();
                            let (tops, feet) = ((top(a), top(b)), (foot_y(over, under, a), foot_y(over, under, b)));
                            let into = if wet(over) { &mut out.water } else { &mut out.ground };
                            into.wall(tops.0, tops.1, feet, || bands(wet(over), (a, b), tops, feet));
                        }
                    };
                    face(tile, beside, a, b);
                    // A region's face over this tile is this tile's to
                    // stand: its outline has none toward a tile drawn as
                    // itself.
                    if at(beside.0, beside.1) != FANNED && at(beside.0, beside.1) != VOID {
                        face(beside, tile, b, a);
                    }
                }
            }
        }
        out
    }
}

/// The corners kept of a stretch of outline, by their number along it: its
/// ends, and every one between that, at its `place`, stands further off the
/// line through those kept beside it than the tolerance there. The same
/// corners whichever end it is told from.
fn thin(corners: &[Corner], place: &impl Fn(Corner) -> Vec2, tolerance: &impl Fn(Vec2) -> f32) -> Vec<usize> {
    let n = corners.len();
    let back = corners[0] > corners[n - 1] || (corners[0] == corners[n - 1] && n > 2 && corners[1] > corners[n - 2]);
    let points: Vec<Vec2> = if back { corners.iter().rev().map(|&c| place(c)).collect() } else { corners.iter().map(|&c| place(c)).collect() };
    let mut keep = vec![false; n];
    (keep[0], keep[n - 1]) = (true, true);
    let mut spans = vec![(0, n - 1)];
    while let Some((a, b)) = spans.pop() {
        let (from, along) = (points[a], points[b] - points[a]);
        let off = |p: Vec2| {
            let t = if along.length_squared() > 0.0 { ((p - from).dot(along) / along.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
            p.distance(from + along * t)
        };
        let mut furthest: Option<(usize, f32)> = None;
        for k in a + 1..b {
            let d = off(points[k]);
            if d > tolerance(points[k]) && furthest.is_none_or(|(_, best)| d > best) {
                furthest = Some((k, d));
            }
        }
        if let Some((k, _)) = furthest {
            keep[k] = true;
            spans.push((a, k));
            spans.push((k, b));
        }
    }
    (0..n).filter(|&k| keep[if back { n - 1 - k } else { k }]).collect()
}

impl Surface {
    /// A face under the edge from `a` to `b` of a top, down to where what
    /// lies across it stands at each end, facing that: none where that
    /// stands no lower, and closed on the top at an end where it does
    /// not. It looks as its `bands` do, and square to itself where they do
    /// not say.
    fn wall(&mut self, a: Vec3, b: Vec3, across: (f32, f32), bands: impl FnOnce() -> Vec<Band>) {
        if a.y <= across.0 + 1e-4 && b.y <= across.1 + 1e-4 {
            return;
        }
        let n = (b - a).with_y(0.0).cross(Vec3::NEG_Y).normalize_or_zero();
        let (low_a, low_b) = (across.0.min(a.y), across.1.min(b.y));
        for band in bands() {
            let base = self.positions.len() as u32;
            let looks = band.looks.map(|looks| looks.map_or(n, |way| way.extend(0.0).xzy()).to_array());
            for (top, low, share, looks) in [(a, low_a, band.to, looks[0]), (b, low_b, band.to, looks[1]), (b, low_b, band.from, looks[1]), (a, low_a, band.from, looks[0])] {
                self.positions.push([top.x, low + (top.y - low) * share, top.z]);
                self.normals.push(looks);
                self.falls.push([1.0 - share, top.y - low]);
            }
            self.faces.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    }

    /// A tile's own top: the six triangles about its middle through its
    /// corners, counted round it, each vertex with the way it faces.
    fn fan(&mut self, centre: Vec3, facing: Vec3, rim: [Vec3; 6], facings: [Vec3; 6]) {
        let base = self.positions.len() as u32;
        self.positions.push(centre.to_array());
        self.positions.extend(rim.map(|p| p.to_array()));
        self.normals.push(facing.to_array());
        self.normals.extend(facings.map(|n| n.to_array()));
        self.falls.extend([[0.0; 2]; 7]);
        for i in 0..6 {
            self.indices.extend([base, base + 1 + (i + 1) % 6, base + 1 + i]);
        }
    }

    /// A region's top within its outlines. An outline told round its
    /// region as the tiles' corners are counted is a rim, and one told
    /// the other way a hole in the smallest rim it lies within. A region
    /// has a rim for each piece of it: what went into a region is drawn
    /// as it wherever it lies, and may lie apart from the rest. Each corner
    /// stands where `stand` has it. Gives each vertex laid, in turn: its
    /// corner, and the way the triangles about it face, each by its area.
    /// It is laid facing up.
    fn top(&mut self, loops: Vec<Vec<Corner>>, stand: impl Fn(Corner) -> Vec3) -> Vec<(Corner, Vec3)> {
        let mut laid = Vec::new();
        let area = |ring: &[(Corner, Vec3)]| (0..ring.len()).map(|i| ring[i].1.xz().perp_dot(ring[(i + 1) % ring.len()].1.xz())).sum::<f32>();
        let within = |p: Vec2, ring: &[(Corner, Vec3)]| {
            (0..ring.len()).filter(|&i| {
                let (a, b) = (ring[i].1.xz(), ring[(i + 1) % ring.len()].1.xz());
                (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x)
            }).count() % 2 == 1
        };
        let stood = loops.into_iter().map(|ring| ring.into_iter().map(|corner| (corner, stand(corner))).collect::<Vec<_>>());
        let (mut rims, holes): (Vec<Vec<(Corner, Vec3)>>, Vec<Vec<(Corner, Vec3)>>) = stood.partition(|ring| area(ring) > 0.0);
        rims.sort_by(|a, b| area(a).total_cmp(&area(b)));
        let mut held: Vec<Vec<Vec<(Corner, Vec3)>>> = vec![Vec::new(); rims.len()];
        for hole in holes {
            if let Some(rim) = rims.iter().position(|rim| within(hole[0].1.xz(), rim)) {
                held[rim].push(hole);
            }
        }
        for (rim, holes) in rims.into_iter().zip(held) {
            let mut starts = Vec::new();
            let mut points = rim;
            for hole in holes {
                starts.push(points.len());
                points.extend(hole);
            }
            let flat: Vec<f64> = points.iter().flat_map(|(_, p)| [p.x as f64, p.z as f64]).collect();
            let Ok(triangles) = earcutr::earcut(&flat, &starts, 2) else { continue };
            let base = self.positions.len();
            self.positions.extend(points.iter().map(|(_, p)| p.to_array()));
            self.falls.extend(std::iter::repeat_n([0.0; 2], points.len()));
            let mut facings = vec![Vec3::ZERO; points.len()];
            for t in triangles.chunks_exact(3) {
                let (a, b, c) = (points[t[0]].1, points[t[1]].1, points[t[2]].1);
                let facing = (b - a).cross(c - a);
                let order = if facing.y > 0.0 { [t[0], t[1], t[2]] } else { [t[0], t[2], t[1]] };
                for i in order {
                    facings[i] += facing * facing.y.signum();
                }
                self.indices.extend(order.map(|i| (base + i) as u32));
            }
            self.normals.extend(std::iter::repeat_n(Vec3::Y.to_array(), points.len()));
            laid.extend(points.iter().map(|&(corner, _)| corner).zip(facings));
        }
        laid
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// No corner bent.
    fn straight(_: i32, _: i32) -> Bends {
        Bends::default()
    }

    fn tops(surface: &Surface) -> Vec<Vec3> {
        surface.positions.iter().zip(&surface.normals).filter(|(_, n)| n[1] > 0.5).map(|(p, _)| Vec3::from_array(*p)).collect()
    }

    /// A level plateau in the sea is one top at its own height with a
    /// wall round it, however far the eye: a flat region costs a few
    /// triangles at any distance and stands where its tiles do.
    #[test]
    fn a_plateau_is_a_level_top_within_its_outline() {
        let ranked = rank(24, |q, r| (hex_distance(q, r) <= 12).then_some((Ground::level(5), None)));
        let (near, far) = (ranked.mesh(Vec2::ZERO, 0.0, (0.0, 0.0), &straight, &[]).ground, ranked.mesh(Vec2::new(4000.0, 0.0), 0.002, (0.0, 0.0), &straight, &[]).ground);
        for ground in [&near, &far] {
            assert!(tops(ground).iter().all(|p| (p.y - height_y(5.0)).abs() < 1e-3 || p.y < height_y(1.0)), "a top off its level");
            assert!(!ground.faces.is_empty(), "no wall stands round it");
        }
        let triangles = |ground: &Surface| ground.indices.len() + ground.faces.len();
        assert!(triangles(&far) < triangles(&near) / 4, "the far one is no coarser: {} of {}", triangles(&far), triangles(&near));
        let reach = |ground: &Surface| tops(ground).iter().filter(|p| p.y > height_y(4.0)).map(|p| p.xz().length()).fold(0.0, f32::max);
        assert!((reach(&near) - reach(&far)).abs() < 0.002 * 4000.0, "the far outline stands off the tiles' by more than its tolerance");
    }

    /// What stands on a tile goes with the ground drawn there: where a
    /// plateau and the knoll on it are one top from afar, all that stands on
    /// either stands on that, and drawn as themselves each stands at its own
    /// height.
    #[test]
    fn what_stands_on_a_tile_goes_with_its_ground() {
        let level = |q: i32, r: i32| if hex_distance(q, r) <= 1 { 7 } else { 5 };
        let ranked = rank(24, |q, r| (hex_distance(q, r) <= 12).then_some((Ground::level(level(q, r)), None)));
        let standing = [(0, 0), (6, 0)];
        assert_eq!(ranked.mesh(Vec2::ZERO, 0.002, (0.0, 0.0), &straight, &standing).raised, [0.0, 0.0]);
        let far = ranked.mesh(Vec2::new(4000.0, 0.0), 0.002, (0.0, 0.0), &straight, &standing);
        let drawn: Vec<f32> = tops(&far.ground).iter().map(|p| p.y).filter(|&y| y > height_y(1.0)).collect();
        for (&(q, r), raised) in standing.iter().zip(&far.raised) {
            let foot = height_y(level(q, r) as f32) + raised;
            assert!(!drawn.is_empty() && drawn.iter().all(|y| (y - foot).abs() < 1e-3), "({q}, {r}) stands at {foot} on ground drawn at {drawn:?}");
        }
        assert_ne!(far.raised, [0.0, 0.0], "the knoll is still drawn from afar");
    }

    /// A ramp climbing a level a tile is one slope from afar: its treads
    /// go into each other, no wall stands between them, and its top still
    /// runs from its foot to its head.
    #[test]
    fn a_ramp_far_off_is_one_slope() {
        let ramp = |q: i32, r: i32| ((0..=20).contains(&q) && r.abs() <= 3).then_some((Ground::level(q + 1), None));
        let ranked = rank(40, ramp);
        let relief = ranked.mesh(Vec2::new(900.0, 0.0), 0.002, (0.0, 0.0), &straight, &[]);
        assert_eq!(relief.regions, 2, "the ramp and the sea");
        let heights: Vec<f32> = tops(&relief.ground).iter().map(|p| p.y).collect();
        let (low, high) = heights.iter().fold((f32::MAX, f32::MIN), |(low, high), &y| (low.min(y), high.max(y)));
        assert!(high > height_y(19.0) && low < height_y(2.5), "the slope runs {low} to {high}");
        // Its walls are its sides alone: none faces along the climb but
        // the one under its head.
        let along = relief.ground.normals.iter().zip(&relief.ground.positions).filter(|(n, p)| n[0].abs() > 0.9 && p[1] > height_y(2.0) && p[1] < height_y(18.0)).count();
        assert_eq!(along, 0, "a wall stands across the ramp");
    }

    /// A river over a plateau, falling from one reach to a lower one:
    /// land at nine, and along one row a bed with water over it, at
    /// eight west of the middle and at three east of it.
    fn river(q: i32, r: i32) -> Option<(Ground, Option<Ground>)> {
        (hex_distance(q, r) <= 12).then(|| match (r == 0 && q.abs() <= 8, q < 0) {
            (false, _) => (Ground::level(9), None),
            (true, true) => (Ground::level(7), Some(Ground::level(8))),
            (true, false) => (Ground::level(2), Some(Ground::level(3))),
        })
    }

    /// A river is drawn as water at its own surface, near and far, with
    /// a face where it falls, and no ground is drawn over where it runs.
    #[test]
    fn a_river_is_water_at_its_surface_however_far() {
        let ranked = rank(24, river);
        for eye in [Vec2::ZERO, Vec2::new(3000.0, 0.0)] {
            let relief = ranked.mesh(eye, 0.002, (0.0, 0.0), &straight, &[]);
            let (upper, lower) = (height_y(7.5), height_y(2.5));
            let surface = tops(&relief.water);
            assert!(!surface.is_empty() && surface.iter().all(|p| (p.y - upper).abs() < 1e-3 || (p.y - lower).abs() < 1e-3), "water off its surface from {eye}");
            assert!(surface.iter().any(|p| (p.y - upper).abs() < 1e-3) && surface.iter().any(|p| (p.y - lower).abs() < 1e-3), "a reach is missing from {eye}");
            let fall = relief.water.falls.iter().map(|fall| fall[1]).fold(0.0, f32::max);
            assert!((fall - (upper - lower)).abs() < 1e-3, "the fall stands {fall} from {eye}");
        }
        // Seen close, the land's tops lie wholly off the river's row.
        let near = ranked.mesh(Vec2::ZERO, 0.002, (0.0, 0.0), &straight, &[]).ground;
        let over = near.indices.chunks_exact(3).filter(|t| {
            let middle = t.iter().map(|&i| Vec3::from_array(near.positions[i as usize])).sum::<Vec3>() / 3.0;
            (-8..=8).any(|q| spot(q, 0).distance(middle.xz()) < 0.4)
        });
        assert_eq!(over.count(), 0, "ground is drawn over the river");
    }

    /// The tiles about the centre as a map, their corners bent as its are.
    fn bent(ground: impl Fn(i32, i32) -> Option<Ground>) -> crate::resources::map::Map {
        let map = crate::resources::map::Map::new(qrz::Map::new(common::grid::HEX_RADIUS, RISE));
        for (q, r) in (-24..=24).flat_map(|q| (-24..=24).map(move |r| (q, r))) {
            map.insert(qrz::Qrz { q, r, z: ground(q, r).unwrap().z }, crate::components::entity_type::EntityType::Unset);
        }
        crate::outline::bent::bend(&map, qrz::Qrz { q: 0, r: 0, z: 0 }, 24, 1);
        map
    }

    /// The light runs over the far ground without a break but at a cliff's
    /// lip and its foot: tops that share a corner face one way there, and
    /// walls that share an upright edge look one way at every height of it.
    /// So it is among regions near and far, and where they meet the tiles
    /// drawn each as itself: broken ground, some of it a walk apart and some
    /// a cliff, with a river through it.
    #[test]
    fn the_far_ground_is_lit_as_one_surface() {
        let land = |q: i32, r: i32| {
            let level = [3, 9, 10, 11, 17, 18, 30][crate::outline::bent::drawn(q.div_euclid(3), r.div_euclid(3), 1) as usize % 7];
            (hex_distance(q, r) <= 22).then_some((Ground::level(level), (r == 7).then_some(Ground::level(level + 1))))
        };
        let ranked = rank(26, land);
        let map = bent(|q, r| Some(land(q, r).map_or(Ground::level(SEABED), |(ground, _)| ground)));
        let bends = |q: i32, r: i32| map.bends_at(q, r);
        for (eye, tiles) in [(Vec2::ZERO, (9.0, 15.0)), (Vec2::new(300.0, 0.0), (0.0, 0.0)), (Vec2::new(1200.0, 0.0), (0.0, 0.0))] {
            let ground = ranked.mesh(eye, 0.002, tiles, &bends, &[]).ground;
            let mut corners: HashMap<[i64; 3], Vec3> = HashMap::new();
            let mut shared = 0;
            for &i in &ground.indices {
                let facing = Vec3::from_array(ground.normals[i as usize]);
                let first = *corners.entry(ground.positions[i as usize].map(|x| (x as f64 * 100.0).round() as i64)).or_insert(facing);
                shared += (first != facing) as usize;
                assert!(first.distance(facing) < 1e-3, "at {:?} one top faces {first} and one {facing}, from {eye}", ground.positions[i as usize]);
            }
            let met = crate::surface::tests::faces_look_one_way(ground.faces.chunks_exact(6), &ground.positions, &ground.normals);
            assert!(met > 50 && corners.len() > 50, "{met} stretches of edges met and {} corners, {shared} told twice, from {eye}", corners.len());
        }
    }

    /// Round the edge of the eye's own tiles every tile is drawn as the
    /// tile mesh draws it, its corners bent as its are, and nothing is
    /// drawn under the tiles: terraces a walk and a face apart, with a river
    /// through them.
    #[test]
    fn round_the_tiles_edge_each_tile_is_drawn_as_itself() {
        let land = |q: i32, r: i32| {
            let ground = Ground::through(30.0 + (q.div_euclid(4) * 2 + r.div_euclid(5)) as f64 + 0.2 * (q.rem_euclid(4)) as f64);
            (hex_distance(q, r) <= 22).then_some((ground, (r == 7).then_some(Ground::level(ground.z + 1))))
        };
        let ranked = rank(26, land);
        let (from, to) = (9.0, 15.0);
        let ground = |q: i32, r: i32| Some(land(q, r).map_or(Ground::level(SEABED), |(ground, _)| ground));
        let map = bent(ground);
        let bends = |q: i32, r: i32| map.bends_at(q, r);
        let relief = ranked.mesh(Vec2::ZERO, 0.002, (from, to), &bends, &[]);
        let lattice = summary_lattice(0);
        let (mut fanned, mut wet) = (0, 0);
        for q in -22..=22 {
            for r in -22..=22 {
                let far = spot(q, r).length();
                if hex_distance(q, r) > 22 || far < from || far >= to {
                    continue;
                }
                let drawn = |surface: &Surface, at: Vec3| surface.positions.iter().any(|p| Vec3::from_array(*p).distance(at) < 1e-3);
                if let Some(water) = land(q, r).and_then(|(_, water)| water) {
                    wet += 1;
                    assert!(drawn(&relief.water, spot(q, r).extend(height_y(water_under(water.above(0), 0.0))).xzy()), "no water at ({q}, {r})");
                } else {
                    fanned += 1;
                    let fan = cell_fan(&lattice, (q, r), bends(q, r), qrz::Qrz { q: 0, r: 0, z: 0 }, ground).expect("every tile about it is read");
                    assert!(drawn(&relief.ground, fan.outline.middle.extend(fan.centre_y).xzy()), "no middle at ({q}, {r})");
                    for (k, offset) in fan.outline.corners.into_iter().enumerate() {
                        assert!(drawn(&relief.ground, (fan.outline.middle + offset).extend(fan.corner_y[k]).xzy()), "corner {k} of ({q}, {r}) is off the tile's");
                    }
                }
            }
        }
        assert!(fanned > 100 && wet > 5, "{fanned} tiles and {wet} of water stood in the strip");
        let nearest = relief.ground.positions.iter().chain(&relief.water.positions).map(|p| Vec2::new(p[0], p[2]).length()).fold(f32::MAX, f32::min);
        assert!(nearest > from - 1.01, "ground is drawn {nearest} from the eye, under its tiles");
    }
}
