//! The far ground: an island's tiles as one mesh, thinned by how far
//! each part of it stands from the eye, with no lattice of wider cells.
//!
//! What is drawn is the skin of the rock, in level panes ([`Skin`]): a tile
//! of the open ground is one, and under it the floor of what is hollow and
//! the rock over that, seen from beneath, are two more. Over each edge of a
//! pane the skin goes on to one other, up or down the face there or straight
//! on ([`Skin::across`]), so a mouth is open, a cliff is closed and a bridge
//! has the sky under it by the one rule.
//!
//! The panes are parted into regions, each those of a kind joined at one
//! level: the ground's where a tile is dry, a floor's, a roof's, and water's
//! where a river or a lake stands over a tile, so water is regions of its
//! own, drawn as water.
//! [`rank`] merges them once, the least first: a region goes into the one
//! beside it that costs least, and keeps that cost as its rank. Into one
//! a walk from it, the two become one plane, and the cost is how far
//! they then stand off it: the treads of a ramp go into each other at no
//! cost and are one slope, and a river's reaches one fall of water. Into
//! one a face from it, it is drawn level with what stands beside it there,
//! and that one stays as it was, so a mesa keeps its level top; the cost is
//! how far its own tiles stand off that. What stands beside it is asked and
//! never the other's plane, which was fitted to tiles that may lie an island
//! away by then. Either costs no less than the tallest face of the tiles
//! between the two, which is drawn no more once they are one, and no more
//! than the region is wide. A region
//! goes into its own kind alone: a bank merged over its river would bury
//! it, and a floor merged into the ground before its mouth would be lit as
//! that is. Water goes into water a walk from it alone: a reach over a fall
//! is never sunk to the reach under it. And no region comes to lie over
//! itself, as a way that winds up through the rock would. What is hollow
//! has no other to go into: it is given up whole, and the rock drawn solid
//! there, once all of it is narrower than the tolerance.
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
//! nothing, and there each tile is drawn by the tile mesh's own drawing of
//! it (`crate::summary_mesh::Tiles`), hollows and all, its
//! corners where a cliff bends them (`common::corner::Bend`): the two are
//! one surface where one hands over to the other. Past it they stand at the
//! hexagons', which from there is less than a pixel off. Nearer than that
//! nothing is drawn: the tiles stand there.

use std::cmp::Reverse;
use std::cell::RefCell;
use std::collections::{BTreeMap, BinaryHeap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use bevy::math::{Vec2, Vec3, Vec3Swizzles};
use common::corner::{Bends, CORNER_NEIGHBOURS};
use common::grid::{Floor, Ground, RISE};

use crate::outline::{self, Outline};
use crate::summary::{summary_lattice, VX2, VZ2};
use crate::summary_mesh::{Parts, Tiles};
use crate::surface::{banded, fan_height, height_y, joined, own_corner_normal, own_corner_z, tile_walks, water_under, Band, Rock};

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

/// Corner `k` of a tile, counted round it.
fn corner_of((q, r): (i32, i32), k: usize) -> Corner {
    (3 * q + VX2[k], 2 * r + q + VZ2[k])
}

/// The three tiles that meet at a corner.
fn about(corner: Corner) -> [(i32, i32); 3] {
    let (q, r, i) = (0..6)
        .find_map(|i| {
            let (x, z) = (corner.0 - VX2[i], corner.1 - VZ2[i]);
            (x.rem_euclid(3) == 0 && (z - x / 3).rem_euclid(2) == 0).then(|| (x / 3, (z - x / 3) / 2, i))
        })
        .expect("a corner is some tile's");
    let [a, b] = CORNER_NEIGHBOURS[i];
    [(q, r), (q + a.0, r + a.1), (q + b.0, r + b.1)]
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

/// A column of an island as it is read: its ground open to the sky, the
/// river or the lake over that, and the tiles under it, highest first.
pub struct Column {
    pub ground: Ground,
    pub water: Option<Ground>,
    pub under: Vec<Floor>,
}

/// What of its column a thing is on: the open ground, the so-manieth tile
/// under it, highest first, or the rock over that one, which it hangs from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Foothold {
    Open,
    Floor(u8),
    Roof(u8),
}

/// What a region's panes are.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Ground,
    Floor,
    Roof,
    Water,
}

/// The rock's skin over an island's tiles, each by its place from a centre:
/// its panes, and which of the tiles under the ground are open. Where one is
/// not, the rock is solid.
struct Skin {
    panes: Arc<Panes>,
    /// The number of every tile under the ground that is open, a column's
    /// together, highest first, and those tiles themselves.
    held: Vec<usize>,
    under: Vec<Floor>,
    /// Where in `held` each hollow column's begin, and how many it has.
    columns: Vec<(usize, usize)>,
}

/// Every pane of the skin there is, each by its number, whether or not it is
/// open: the open ground of every column first, a pane to a column, and then
/// two panes to each tile under it, its floor and the rock over that.
struct Panes {
    /// The tiles held, a row to each `q` from this one on, and one row more,
    /// where they end.
    q: i32,
    rows: Vec<Row>,
    /// The row of every so-manieth pane of the open ground
    /// ([`Panes::STRIDE`]), which a pane's own is found from.
    row_of: Vec<u32>,
    /// Each pane's own ground, a roof's where the rock begins; none where
    /// it is not the island's.
    ground: Vec<Packed>,
    /// The river or lake over each, none where it is dry or under the sea.
    water: Vec<Packed>,
    /// Which of the hollow columns each column is, from one: none is hollow
    /// at nought.
    hollow: Vec<u32>,
    /// Every tile under the ground, and the column each is in.
    floors: Vec<Floor>,
    lies: Vec<(i32, i32)>,
}

/// The tiles of one `q` that are held, from the first of the island's to the
/// last and those beside them: the `r` of the first of them, and its number.
struct Row {
    r: i32,
    at: usize,
}

/// A ground, or none, in four bytes, where the two as they are take twelve:
/// its height in steps of its [`Ground::FINE`].
#[derive(Clone, Copy)]
struct Packed(i32);

impl Packed {
    const NONE: Packed = Packed(i32::MIN);
    const LEVEL: i32 = Ground::FINE as i32;

    fn of(ground: Option<Ground>) -> Packed {
        ground.map_or(Self::NONE, |ground| Packed(ground.z * Self::LEVEL + ground.fine as i32))
    }

    fn ground(self) -> Option<Ground> {
        (self.0 != Self::NONE.0).then(|| {
            let z = (self.0 + Self::LEVEL / 2).div_euclid(Self::LEVEL);
            Ground { z, fine: (self.0 - z * Self::LEVEL) as i8 }
        })
    }
}

impl std::ops::Deref for Skin {
    type Target = Panes;

    fn deref(&self) -> &Panes {
        &self.panes
    }
}

impl Skin {
    fn read(radius: i32, mut column_at: impl FnMut(i32, i32) -> Option<Column>) -> Skin {
        // Water at nought is the sea's, the one plane.
        let fresh = |water: Option<Ground>| water.filter(|water| water.z > 0);
        let (mut read, mut floors, mut lies) = (Vec::new(), Vec::new(), Vec::new());
        let mut columns = 0;
        for q in -radius..=radius {
            for r in (-radius).max(-radius - q)..=radius.min(radius - q) {
                let Some(column) = column_at(q, r) else { continue };
                let hollow = !column.under.is_empty();
                columns += u32::from(hollow);
                read.push(((q, r), column.ground, fresh(column.water), if hollow { columns } else { 0 }));
                lies.extend(column.under.iter().map(|_| (q, r)));
                floors.extend(column.under);
            }
        }
        let first = -radius - 1;
        let mut spans = vec![(i32::MAX, i32::MIN); (2 * radius + 3) as usize];
        for &((q, r), ..) in &read {
            for [(dq, dr), _] in CORNER_NEIGHBOURS {
                let (from, to) = &mut spans[(q + dq - first) as usize];
                (*from, *to) = ((*from).min(r + dr), (*to).max(r + dr + 1));
            }
        }
        let mut open = 0;
        let mut rows: Vec<Row> = Vec::with_capacity(spans.len() + 1);
        for (from, to) in spans {
            rows.push(Row { r: from, at: open });
            open += (from..to).len();
        }
        rows.push(Row { r: 0, at: open });
        let row_of = (0..open).step_by(Panes::STRIDE).map(|pane| rows.partition_point(|row| row.at <= pane) as u32 - 1).collect();
        // An island is held for as long as it is in reach, so with no room to
        // spare: a list that grows by itself doubles.
        let all = open + 2 * floors.len();
        let mut panes = Panes { q: first, rows, row_of, ground: Vec::with_capacity(all), water: Vec::with_capacity(all), hollow: vec![0; open], floors, lies };
        panes.ground.resize(open, Packed::NONE);
        panes.water.resize(open, Packed::NONE);
        for (tile, ground, water, hollow) in read {
            let pane = panes.top(tile).expect("every tile read is held");
            (panes.ground[pane], panes.water[pane], panes.hollow[pane]) = (Packed::of(Some(ground)), Packed::of(water), hollow);
        }
        for floor in &panes.floors {
            panes.ground.extend([floor.ground, floor.roof].map(|ground| Packed::of(Some(ground))));
            panes.water.extend([Packed::of(fresh(floor.water.map(|water| water.surface))), Packed::NONE]);
        }
        Skin::of(Arc::new(panes), |_| true)
    }

    /// The skin of an island with the tiles under its ground that `open`
    /// says, by their numbers, and solid rock where the rest lie.
    fn of(panes: Arc<Panes>, open: impl Fn(usize) -> bool) -> Skin {
        let mut skin = Skin { held: Vec::new(), under: Vec::new(), columns: Vec::new(), panes };
        for (floor, &tile) in skin.panes.lies.iter().enumerate() {
            if floor == 0 || skin.panes.lies[floor - 1] != tile {
                skin.columns.push((skin.held.len(), 0));
            }
            if open(floor) {
                skin.held.push(floor);
                skin.under.push(skin.panes.floors[floor]);
                skin.columns.last_mut().expect("a floor is in a column").1 += 1;
            }
        }
        skin
    }

    /// Where in `held` a column's tiles under its ground are.
    fn range(&self, tile: (i32, i32)) -> std::ops::Range<usize> {
        match self.top(tile).map_or(0, |top| self.hollow[top]) {
            0 => 0..0,
            n => {
                let (from, count) = self.columns[n as usize - 1];
                from..from + count
            }
        }
    }

    /// The tiles under a column's ground, highest first.
    fn under(&self, tile: (i32, i32)) -> &[Floor] {
        &self.under[self.range(tile)]
    }

    /// The tiles of a column held, highest first: the pane of each and that of
    /// the rock over it, none over the open ground.
    fn tiles_of(&self, tile: (i32, i32)) -> impl Iterator<Item = (usize, Option<usize>)> + '_ {
        let under = self.held[self.range(tile)].iter().map(|&floor| (self.floor_pane(floor), Some(self.floor_pane(floor) + 1)));
        self.top(tile).map(|top| (top, None)).into_iter().chain(under)
    }

    fn panes_of(&self, tile: (i32, i32)) -> impl Iterator<Item = usize> + '_ {
        self.tiles_of(tile).flat_map(|(pane, roof)| std::iter::once(pane).chain(roof))
    }
}

impl Panes {
    const STRIDE: usize = 64;

    /// The pane of a column's open ground, none where it is not held: that is
    /// the sea.
    fn top(&self, (q, r): (i32, i32)) -> Option<usize> {
        let row = usize::try_from(q - self.q).ok()?;
        let (row, next) = (self.rows.get(row)?, self.rows.get(row + 1)?);
        let pane = row.at + usize::try_from(r.checked_sub(row.r)?).ok()?;
        (pane < next.at).then_some(pane)
    }

    fn ground(&self, pane: usize) -> Option<Ground> {
        self.ground[pane].ground()
    }

    fn water(&self, pane: usize) -> Option<Ground> {
        self.water[pane].ground()
    }

    /// Whether a column has tiles under its ground, open or not.
    fn is_hollow(&self, tile: (i32, i32)) -> bool {
        self.top(tile).is_some_and(|top| self.hollow[top] != 0)
    }

    /// Every tile held, in the order of their panes.
    fn tiles(&self) -> impl Iterator<Item = (i32, i32)> + '_ {
        self.rows.windows(2).zip(self.q..).flat_map(|(row, q)| (row[0].r..).take(row[1].at - row[0].at).map(move |r| (q, r)))
    }

    /// Whether a pane is the open ground's.
    fn open(&self, pane: usize) -> bool {
        pane < self.hollow.len()
    }

    fn is_roof(&self, pane: usize) -> bool {
        !self.open(pane) && (pane - self.hollow.len()) % 2 == 1
    }

    /// The tile a pane is of, by its place from the centre.
    fn tile(&self, pane: usize) -> (i32, i32) {
        if self.open(pane) {
            let mut row = self.row_of[pane / Self::STRIDE] as usize;
            while self.rows[row + 1].at <= pane {
                row += 1;
            }
            return (self.q + row as i32, self.rows[row].r + (pane - self.rows[row].at) as i32);
        }
        self.lies[self.floor(pane)]
    }

    fn floor_pane(&self, floor: usize) -> usize {
        self.hollow.len() + 2 * floor
    }

    /// The number of the tile under the ground a pane is of.
    fn floor(&self, pane: usize) -> usize {
        (pane - self.hollow.len()) / 2
    }

    /// The level a pane's rock stands at, the sea's bed all at one.
    fn level(&self, pane: usize) -> i32 {
        self.ground(pane).map_or(SEABED, |ground| ground.z.max(SEABED))
    }

    /// What a pane is drawn as, and at which level.
    fn shows(&self, pane: usize) -> (Kind, i32) {
        match self.water(pane) {
            Some(water) => (Kind::Water, water.z),
            None if self.open(pane) => (Kind::Ground, self.level(pane)),
            None if self.is_roof(pane) => (Kind::Roof, self.level(pane)),
            None => (Kind::Floor, self.level(pane)),
        }
    }
}

impl Skin {
    /// The tile of a column that one with its feet on the level `feet`
    /// beside it meets (`common::grid::stood`): none where it is not held.
    fn met(&self, tile: (i32, i32), feet: i32) -> Option<usize> {
        let top = self.top(tile)?;
        let under = self.under(tile);
        if under.is_empty() {
            return Some(top);
        }
        let ground = self.ground(top).unwrap_or(Ground::level(SEABED));
        let nth = crate::summary_mesh::stood_under(ground, under, feet).and_then(|met| under.iter().position(|floor| std::ptr::eq(floor, met)));
        Some(nth.map_or(top, |nth| self.floor_pane(self.held[self.range(tile)][nth])))
    }

    /// The pane the skin goes on to over side `k` of a pane: the one beside
    /// it at its level, or else the one at the other end of the face that
    /// stands there. What rises past a floor goes up to the rock over it or
    /// to the top of what rises, whichever is lower, and what falls from a
    /// tile goes down to the ground across or to the rock over the next tile
    /// under this one, whichever is higher; and from a roof so the other way
    /// up. Every edge of the skin has two panes, each across it from the
    /// other. None past what is held.
    fn across(&self, pane: usize, k: usize) -> Option<usize> {
        let own = self.tile(pane);
        let (dq, dr) = CORNER_NEIGHBOURS[k][0];
        let beside = (own.0 + dq, own.1 + dr);
        let there = self.top(beside)?;
        if !self.is_hollow(beside) && !self.is_hollow(own) {
            return Some(there);
        }
        let level = self.level(pane);
        // The highest tile across that stands under the level told, the rock
        // over it, and the tile over that.
        let under = |reaches: &dyn Fn(i32) -> bool| {
            let mut over = None;
            for (tile, roof) in self.tiles_of(beside) {
                if reaches(self.level(tile)) {
                    return (Some((tile, roof)), over);
                }
                over = Some(tile);
            }
            (None, over)
        };
        Some(if !self.is_roof(pane) {
            let (tile, over) = under(&|z| z <= level);
            match tile {
                // Air across: down to what stands lower there, or to the
                // rock over the next tile under this one.
                Some((tile, roof)) if roof.is_none_or(|roof| self.level(roof) > level) => {
                    let next = self.tiles_of(own).skip_while(|&(tile, _)| tile != pane).nth(1).and_then(|(_, roof)| roof);
                    next.filter(|&roof| self.level(roof) > self.level(tile)).unwrap_or(tile)
                }
                // Rock across: up to its top, or to the rock over this.
                _ => {
                    let top = over.expect("rock has a top");
                    (!self.open(pane)).then_some(pane + 1).filter(|&roof| self.level(roof) <= self.level(top)).unwrap_or(top)
                }
            }
        } else {
            let floor = pane - 1;
            let (tile, _) = under(&|z| z < level);
            match tile {
                // Air across: up to the rock over it, or to the top of the
                // rock this is the foot of.
                Some((_, roof)) if roof.is_none_or(|roof| self.level(roof) >= level) => {
                    let top = self.tiles_of(own).take_while(|&(tile, _)| tile != floor).last().expect("a tile stands over a roof").0;
                    roof.filter(|&roof| self.level(roof) <= self.level(top)).unwrap_or(top)
                }
                // Rock across: down to where it begins, or to the floor.
                tile => tile.and_then(|(_, roof)| roof).filter(|&roof| self.level(roof) > self.level(floor)).unwrap_or(floor),
            }
        })
    }

    /// How high a pane's rock stands at a corner of its tile, each pane's
    /// ground as `lies` has it: where the corner rule puts it among the
    /// tiles one standing on it meets there, a roof among the rock over
    /// those.
    fn rock_y(&self, pane: usize, corner: Corner, lies: &dyn Fn(usize) -> Option<Ground>) -> f32 {
        let own = self.tile(pane);
        let [a, b] = others(corner, own);
        let grounds = if self.is_roof(pane) {
            let feet = self.floors[self.floor(pane)].ground.z;
            let over = |tile| self.met(tile, feet).filter(|&met| !self.open(met)).and_then(|met| lies(met + 1));
            [lies(pane), over(a), over(b)]
        } else {
            let feet = self.ground(pane).map_or(SEABED, |ground| ground.z);
            let met = |tile| self.met(tile, feet).and_then(lies);
            [lies(pane), met(a), met(b)]
        };
        height_y(own_corner_z(grounds, tile_walks(grounds)).expect("the tile's own ground is there"))
    }
}

/// The two tiles beside `own` that share a corner with it.
fn others(corner: Corner, own: (i32, i32)) -> [(i32, i32); 2] {
    let mut tiles = about(corner);
    let at = tiles.iter().position(|&tile| tile == own).expect("the corner is the tile's");
    tiles.rotate_left(at);
    [tiles[1], tiles[2]]
}

/// An island's tiles, parted into regions and the regions ranked.
pub struct Ranked {
    skin: Skin,
    /// What is hollow, each with all that is open to it under the rock, and
    /// which of them each tile under the ground is of.
    hollows: Vec<Hollow>,
    hollow_of: Vec<u32>,
    /// Each pane's region.
    region: Vec<u32>,
    /// Each region's level, its water's where it is water, and what it is
    /// of.
    level: Vec<i32>,
    kind: Vec<Kind>,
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
    /// what it went into stood beside it.
    sunk: Vec<f32>,
}

/// What lies between a region and one beside it: how many tile edges they
/// share, whether a walk joins them, the levels the other stands at over
/// those edges, summed, and the tallest face of the tiles there, none where
/// every edge is a walk.
#[derive(Clone, Copy, Default)]
struct Border {
    edges: u32,
    walk: bool,
    levels: f32,
    face: i32,
}

impl Border {
    /// The level the other stands at there.
    fn level(&self) -> f32 {
        self.levels / self.edges as f32
    }
}

/// Tiles under the ground, all that are open to each other: where they
/// stand, the mean of their centres, how far the furthest lies from there,
/// and how wide they are, as a region is.
struct Hollow {
    centre: Vec2,
    extent: f32,
    width: f32,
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
    /// How far the rock over each vertex shuts out the sky, as the tiles'
    /// mesh tells it (`crate::summary_mesh::SummaryMeshResult::shut`): of a
    /// region under rock, whole.
    pub shut: Vec<f32>,
    /// The tops' triangles, and the faces' apart from them.
    pub indices: Vec<u32>,
    pub faces: Vec<u32>,
}

/// The far ground drawn for an eye: its ground, its rivers and lakes, how
/// many regions the two draw, and how far over its own height what each
/// thing asked of is on is drawn, in world units: nothing wherever the tile
/// is drawn as itself.
#[derive(Default)]
pub struct Relief {
    pub ground: Surface,
    pub water: Surface,
    pub regions: usize,
    pub raised: Vec<f32>,
}

/// How wide so many tiles are that so many tile edges bound, in world units.
fn width(tiles: f32, edges: f32) -> f32 {
    4.0 * tiles / edges * 3f32.sqrt()
}

/// Parts the tiles within `radius` of the centre, read a column at a time by
/// `column_at` at its place from it, into regions, and ranks every region by
/// merging them, the least costly first. One `column_at` has none for is
/// sea.
pub fn rank(radius: i32, column_at: impl FnMut(i32, i32) -> Option<Column>) -> Ranked {
    let skin = Skin::read(radius, column_at);
    let panes = skin.ground.len();
    let shows: Vec<(Kind, i32)> = (0..panes).map(|pane| skin.shows(pane)).collect();

    let mut region = vec![VOID; panes];
    let (mut level, mut kind, mut area, mut centre) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut sums: Vec<Sums> = Vec::new();
    let mut stack = Vec::new();
    for first in 0..panes {
        if region[first] != VOID {
            continue;
        }
        let (id, shown) = (level.len() as u32, shows[first]);
        let (mut count, mut sum, mut fitted) = (0u32, Vec2::ZERO, Sums::default());
        region[first] = id;
        stack.push(first);
        while let Some(pane) = stack.pop() {
            let (q, r) = skin.tile(pane);
            count += 1;
            sum += spot(q, r);
            fitted.add(1.5 * q as f64, 3f64.sqrt() * (r as f64 + q as f64 / 2.0), shown.1 as f64);
            for beside in (0..6).filter_map(|k| skin.across(pane, k)) {
                if region[beside] == VOID && shows[beside] == shown {
                    region[beside] = id;
                    stack.push(beside);
                }
            }
        }
        kind.push(shown.0);
        level.push(shown.1);
        sums.push(fitted);
        area.push(count as f32);
        centre.push(sum / count as f32);
    }

    // How many tile edges each region shares with each beside it, and how
    // many edges bound it in all.
    let count = level.len();
    let mut extent = vec![0f32; count];
    let mut beside: Vec<BTreeMap<u32, Border>> = vec![BTreeMap::new(); count];
    let mut edges = vec![0f32; count];
    for pane in 0..panes {
        let own = region[pane];
        let (q, r) = skin.tile(pane);
        extent[own as usize] = extent[own as usize].max(spot(q, r).distance(centre[own as usize]));
        for k in 0..6 {
            let other = skin.across(pane, k).map_or(VOID, |beside| region[beside]);
            if other != own {
                edges[own as usize] += 1.0;
                // An edge is told once, for both it lies between.
                if other != VOID && own < other {
                    // Two of a kind alone are ever a walk apart: water and
                    // its bank are not.
                    let (from, to) = (level[own as usize], level[other as usize]);
                    let walk = kind[own as usize] == kind[other as usize] && common::grid::walked(from, to);
                    let face = if walk { 0 } else { (from - to).abs() };
                    for (a, b) in [(own, other), (other, own)] {
                        let border = beside[a as usize].entry(b).or_insert(Border { walk, face, ..Default::default() });
                        border.edges += 1;
                        border.levels += level[b as usize] as f32;
                    }
                }
            }
        }
    }
    // What is hollow, by the floors that go on into each other.
    let mut hollows = Vec::new();
    let mut hollow_of = vec![VOID; skin.floors.len()];
    for first in 0..skin.floors.len() {
        if hollow_of[first] != VOID {
            continue;
        }
        let id = hollows.len() as u32;
        hollow_of[first] = id;
        let (mut held, mut rim) = (vec![first], 0);
        let mut next = 0;
        while next < held.len() {
            for k in 0..6 {
                let floor = skin.floor_pane(held[next]);
                match skin.across(floor, k).filter(|&beside| !skin.open(beside) && !skin.is_roof(beside)).map(|beside| skin.floor(beside)) {
                    Some(beside) if hollow_of[beside] == VOID => {
                        hollow_of[beside] = id;
                        held.push(beside);
                    }
                    Some(_) => {}
                    None => rim += 1,
                }
            }
            next += 1;
        }
        let at = |&floor: &usize| spot(skin.lies[floor].0, skin.lies[floor].1);
        let centre = held.iter().map(at).sum::<Vec2>() / held.len() as f32;
        let extent = held.iter().map(|floor| at(floor).distance(centre)).fold(0.0, f32::max);
        hollows.push(Hollow { centre, extent, width: width(held.len() as f32, rim as f32) });
    }
    // The columns each region might come to lie over itself in: those that
    // hold two panes of its kind.
    let mut twice: HashMap<u32, HashSet<usize>> = HashMap::new();
    for (column, &(from, _)) in skin.columns.iter().enumerate() {
        let held: Vec<usize> = skin.panes_of(skin.lies[from]).collect();
        for &pane in &held {
            if held.iter().filter(|&&other| shows[other].0 == shows[pane].0).count() > 1 {
                twice.entry(region[pane]).or_default().insert(column);
            }
        }
    }
    let over_itself = |twice: &HashMap<u32, HashSet<usize>>, a: u32, b: u32| twice.get(&a).zip(twice.get(&b)).is_some_and(|(a, b)| !a.is_disjoint(b));

    // A region's cost and the one it would go into: the one of its kind
    // beside it that costs least, the longer shared edge between two as
    // cheap. Nothing goes into the sea's bed, and water into none but
    // water a walk from it.
    let bed = |r: usize| level[r] == SEABED && kind[r] != Kind::Water;
    let cost = |r: usize, sums: &[Sums], area: &[f32], edges: &[f32], beside: &[BTreeMap<u32, Border>], twice: &HashMap<u32, HashSet<usize>>| -> Option<(f32, u32)> {
        if bed(r) {
            return None;
        }
        let off = |n: u32, border: &Border| {
            let levels = if border.walk {
                let there = &sums[n as usize];
                let plane = sums[r].with(there).plane();
                sums[r].off(plane).max(there.off(plane))
            } else {
                sums[r].off([0.0, 0.0, border.level() as f64])
            };
            levels.max(border.face as f64) as f32 * RISE
        };
        let takes = |n: u32, walk: bool| !bed(n as usize) && kind[n as usize] == kind[r] && (walk || kind[r] != Kind::Water) && !over_itself(twice, r as u32, n);
        let (off, _, into) = beside[r].iter().filter(|&(&n, border)| takes(n, border.walk)).map(|(&n, border)| (off(n, border), Reverse(border.edges), n)).min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))?;
        Some((off.min(width(area[r], edges[r])), into))
    };
    let mut parent = vec![VOID; count];
    let mut rank = vec![f32::INFINITY; count];
    let mut planes: Vec<Vec<[f32; 3]>> = vec![Vec::new(); count];
    let mut walked: Vec<Option<u32>> = vec![None; count];
    let mut sunk = vec![0f32; count];
    let mut version = vec![0u32; count];
    let mut queue = BinaryHeap::new();
    for r in 0..count {
        if let Some((cost, _)) = cost(r, &sums, &area, &edges, &beside, &twice) {
            queue.push(Reverse((cost.to_bits(), r as u32, 0u32)));
        }
    }
    while let Some(Reverse((queued, r, at))) = queue.pop() {
        let r = r as usize;
        if version[r] != at || parent[r] != VOID {
            continue;
        }
        let Some((paid, into)) = cost(r, &sums, &area, &edges, &beside, &twice) else { continue };
        // What it would go into has changed since it was queued, and it
        // costs more now: it waits its turn again.
        if paid > f32::from_bits(queued) * 1.01 + 1e-4 {
            queue.push(Reverse((paid.to_bits(), r as u32, at)));
            continue;
        }
        let n = into as usize;
        parent[r] = into;
        rank[r] = paid;
        if let Some(columns) = twice.remove(&(r as u32)) {
            twice.entry(into).or_default().extend(columns);
        }
        let border = beside[r][&into];
        sunk[r] = border.level();
        if border.walk {
            sums[n] = sums[n].with(&sums[r]);
            walked[r] = Some(planes[n].len() as u32);
            planes[n].push(sums[n].plane().map(|part| part as f32));
        }
        edges[n] += edges[r] - 2.0 * border.edges as f32;
        area[n] += area[r];
        let gone = std::mem::take(&mut beside[r]);
        beside[n].remove(&(r as u32));
        // What a walk joined to it is a walk from what it went into only
        // where it went in by a walk: else its tiles stand on the other's
        // plane, a face from where they stood.
        for (&m, &there) in gone.iter().filter(|(&m, _)| m != into) {
            let mut here = beside[m as usize].remove(&(r as u32)).expect("what lies beside a region has it beside it");
            if !border.walk {
                here.levels = sunk[r] * here.edges as f32;
            }
            for (a, b, more) in [(m as usize, into, here), (n, m, there)] {
                let held = beside[a].entry(b).or_default();
                *held = Border { edges: held.edges + more.edges, walk: held.walk || (more.walk && border.walk), levels: held.levels + more.levels, face: held.face.max(more.face) };
            }
        }
        for m in gone.keys().copied().chain([into]) {
            let m = m as usize;
            version[m] += 1;
            if let Some((cost, _)) = cost(m, &sums, &area, &edges, &beside, &twice) {
                queue.push(Reverse((cost.to_bits(), m as u32, version[m])));
            }
        }
    }
    Ranked { skin, hollows, hollow_of, region, level, kind, parent, rank, centre, extent, planes, walked, sunk }
}

/// An edge of a pane with another region across it: the corner it runs from,
/// counted round the pane's tile, what lies across, the pane, and which of
/// its sides it is.
#[derive(Clone, Copy)]
struct Edge {
    from: Corner,
    other: u32,
    pane: usize,
    side: usize,
}

/// A stretch of a region's outline between two corners kept, with what lies
/// across it, and the edges it begins and ends with.
struct Stretch {
    own: u32,
    other: u32,
    from: Corner,
    to: Corner,
    first: Edge,
    last: Edge,
}

impl Ranked {
    pub fn regions(&self) -> usize {
        self.level.len()
    }

    /// The island's own ground at a tile, by its place from the centre:
    /// none where the tile is not the island's.
    pub fn ground_at(&self, q: i32, r: i32) -> Option<Ground> {
        self.skin.ground(self.skin.top((q, r))?)
    }

    /// Where the rock over the highest of the tiles under a column's ground
    /// begins, as [`Ranked::ground_at`] gives the ground: none where nothing
    /// is hollow there.
    pub fn highest_roof(&self, q: i32, r: i32) -> Option<Ground> {
        let floor = *self.skin.held[self.skin.range((q, r))].first()?;
        self.skin.ground(self.skin.floor_pane(floor) + 1)
    }

    /// The pane a thing standing on or hung from its column is on.
    fn pane(&self, tile: (i32, i32), on: Foothold) -> usize {
        let floor = |nth: u8| self.skin.floor_pane(self.skin.held[self.skin.range(tile)][nth as usize]);
        match on {
            Foothold::Open => self.skin.top(tile).expect("a tile of the island"),
            Foothold::Floor(nth) => floor(nth),
            Foothold::Roof(nth) => floor(nth) + 1,
        }
    }

    /// How high what a thing of a tile is on stands at a place, from the
    /// centre tile's middle, its corners at the hexagon's.
    pub fn stands_at(&self, (q, r): (i32, i32), on: Foothold, at: Vec2) -> f32 {
        let pane = self.pane((q, r), on);
        let lies = |pane: usize| self.skin.ground(pane);
        let corners = std::array::from_fn(|k| self.skin.rock_y(pane, corner_of((q, r), k), &lies));
        let middle = height_y(lies(pane).expect("a tile of the island").above(0));
        fan_height(at, &Outline::new(spot(q, r), Bends::default()), middle, corners)
    }

    /// The ground and the water drawn for an eye at `eye`, in the frame
    /// of the centre tile. The eye's own tiles are drawn about it out to
    /// an edge: nothing is drawn nearer than `tiles.0`, where they stand
    /// over it; from there to `tiles.1`, the strip the edge moves in
    /// before this is drawn again, each tile is drawn as the tile mesh
    /// draws it; and past that nothing smaller than `slope` times its
    /// distance beyond is kept. The sea's bed is not drawn, nor the
    /// ground under a river or a lake. `bends` is where a tile's corners
    /// stand off its hexagon's, asked of the strip's alone. `standing` is
    /// what each thing of the island is on, which is told how that is drawn
    /// ([`Relief::raised`]).
    pub fn mesh(&self, eye: Vec2, slope: f32, tiles: (f32, f32), bends: &dyn Fn(i32, i32) -> Bends, standing: &[((i32, i32), Foothold)]) -> Relief {
        let count = self.level.len();
        // The tolerance at the nearest that what lies about a place comes.
        let nearest = |centre: Vec2, extent: f32| (tolerance(eye, slope, tiles.1, centre) - slope * extent).max(0.0);
        let skin = &Skin::of(self.skin.panes.clone(), |floor| {
            let hollow = &self.hollows[self.hollow_of[floor] as usize];
            hollow.width > nearest(hollow.centre, hollow.extent)
        });
        // The region each is drawn as: itself where its rank stands over
        // the tolerance at the nearest it comes, and wherever that is
        // nothing, else what the one it went into is drawn as.
        let kept = |r: usize| {
            let tolerance = nearest(self.centre[r], self.extent[r]);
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
        let inside = |q: i32, r: i32| skin.top((q, r)).is_some();
        // What each pane is drawn as: nothing under the eye's own tiles,
        // itself round their edge, and past it its region.
        let mut shown = vec![VOID; self.region.len()];
        for (q, r) in skin.tiles() {
            let far = eye.distance(spot(q, r));
            for pane in skin.panes_of((q, r)) {
                shown[pane] = if far < tiles.0 { VOID } else if far < tiles.1 { FANNED } else { drawn[self.region[pane] as usize] };
            }
        }
        // What a tile is drawn as where it is drawn as no region, its panes
        // all alike.
        let at = |q: i32, r: i32| skin.top((q, r)).map_or(VOID, |pane| shown[pane]);
        // What lies across a side of a pane drawn as a region, none where
        // that is the region itself.
        let across = |pane: usize, k: usize| -> Option<u32> {
            let (q, r) = skin.tile(pane);
            let (dq, dr) = CORNER_NEIGHBOURS[k][0];
            let there = at(q + dq, r + dr);
            let other = if there >= FANNED { there } else { shown[skin.across(pane, k).expect("a tile drawn is inside")] };
            (other != shown[pane]).then_some(other)
        };

        // The outlines of every region, each its edges in turn. From one
        // edge the outline goes on round the pane, and over each side with
        // the region itself across it round the pane there.
        let mut bounds: BTreeMap<u32, Vec<Vec<Edge>>> = BTreeMap::new();
        let mut walked = vec![0u8; shown.len()];
        for first in (0..shown.len()).filter(|&pane| shown[pane] < FANNED) {
            for start in 0..6 {
                let (mut pane, mut side) = (first, start);
                let mut outline = Vec::new();
                while walked[pane] & 1 << side == 0 {
                    let Some(other) = across(pane, side) else { break };
                    walked[pane] |= 1 << side;
                    outline.push(Edge { from: corner_of(skin.tile(pane), side), other, pane, side });
                    side = (side + 1) % 6;
                    while across(pane, side).is_none() {
                        pane = skin.across(pane, side).expect("the region goes on inside");
                        side = (side + 4) % 6;
                    }
                }
                if !outline.is_empty() {
                    bounds.entry(shown[first]).or_default().push(outline);
                }
            }
        }

        // The surface each region's tiles are drawn on where it is not
        // drawn as itself. A region kept draws what went into it by a
        // walk on the plane through them all; what went into a region by
        // a walk lies on that region's surface, and what went in by a
        // face lies level where it was sunk to, moved as far as what it
        // went into is itself where that stands.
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
                    let into = self.parent[link] as usize;
                    let moved = if kept(into) { 0.0 } else { on[0] * self.centre[into].x + on[1] * self.centre[into].y + on[2] - self.level[into] as f32 };
                    on = [0.0, 0.0, self.sunk[link] + moved];
                }
                surface[link] = Some(on);
            }
        }
        // Whether a pane is drawn where it stands: round the tiles' edge,
        // and where its region is drawn as itself. Else it is drawn on
        // its region's surface, at this level.
        let itself = |pane: usize| shown[pane] >= FANNED || shown[pane] == self.region[pane];
        let lies = |pane: usize| {
            let (q, r) = skin.tile(pane);
            let [a, b, c] = surface[self.region[pane] as usize].expect("every region's surface is found");
            Ground::through((a * 1.5 * q as f32 + b * 3f32.sqrt() * (r as f32 + q as f32 / 2.0) + c) as f64)
        };
        let wet = |pane: usize| skin.water(pane).is_some();
        // A pane's rock as it is drawn, the bed's under water, and the
        // water over it.
        let ground_of = |pane: usize| -> Option<Ground> {
            Some(if wet(pane) || shown[pane] >= FANNED {
                skin.ground(pane).unwrap_or(Ground::level(SEABED))
            } else if itself(pane) {
                skin.ground(pane).filter(|ground| ground.z > SEABED).unwrap_or(Ground::level(SEABED))
            } else {
                lies(pane)
            })
        };
        let water_of = |pane: usize| -> Option<Ground> { skin.water(pane).map(|water| if itself(pane) { water } else { lies(pane) }) };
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
                let &(q, r) = tiles.iter().min().expect("a corner has its tiles");
                let k = (0..6).find(|&k| corner_of((q, r), k) == corner).expect("the corner is the tile's");
                spot(q, r) + outline::corners(bends(q, r))[k]
            })
        };
        // The pane one afloat on a pane's water meets in another column.
        let afloat = |pane: usize, tile: (i32, i32)| skin.met(tile, skin.water(pane).expect("it is water").z - 1);
        // How high a pane's rock stands at one of its tile's corners, and
        // its water: where the corner rule puts it among the three that meet
        // there, the water among what water they hold.
        let ground_y = |pane: usize, corner: Corner| skin.rock_y(pane, corner, &ground_of);
        let water_y = |pane: usize, corner: Corner| -> f32 {
            let [a, b] = others(corner, skin.tile(pane)).map(|tile| afloat(pane, tile).and_then(water_of));
            let waters = [water_of(pane), a, b];
            height_y(water_under(own_corner_z(waters, tile_walks(waters)).expect("the tile's own water is there"), 0.0))
        };
        // What a pane shows at a corner.
        let top_y = |pane: usize, corner: Corner| if wet(pane) { water_y(pane, corner) } else { ground_y(pane, corner) };
        // How high the rock of a pane stands at a corner: its ground, the
        // bed where water lies there, and no higher than that water where
        // it is drawn off its own level.
        let rock_y = |pane: usize, corner: Corner| if wet(pane) { ground_y(pane, corner).min(water_y(pane, corner)) } else { ground_y(pane, corner) };
        // The pane of a region at a corner of its outline.
        let of = |corner: Corner, region: u32| about(corner).into_iter().flat_map(|tile| skin.panes_of(tile)).find(|&pane| shown[pane] == region).expect("a region's corner is one of its tiles'");

        let raised = standing.iter().map(|&(tile, on)| {
            let pane = self.pane(tile, on);
            let height = |ground: Option<Ground>| height_y(ground.expect("a tile of the island").above(0));
            height(ground_of(pane)) - height(skin.ground(pane))
        });
        let mut out = Relief { regions: bounds.len(), raised: raised.collect(), ..Default::default() };
        let tolerance = |p: Vec2| tolerance(eye, slope, tiles.1, p);
        // By a hollow an outline may go on at a corner with one region across
        // it still, and that region's own outline part there, where the skin
        // is slit between two of its panes. Such a corner is kept for both:
        // how many of the two sides go on is counted here.
        let slit = |edge: &Edge| {
            let (q, r) = skin.tile(edge.pane);
            [(0, 0), CORNER_NEIGHBOURS[edge.side][0], CORNER_NEIGHBOURS[edge.side][1]].iter().any(|&(dq, dr)| skin.is_hollow((q + dq, r + dr)))
        };
        let pair = |corner: Corner, a: u32, b: u32| (corner, a.min(b), a.max(b));
        let mut goes_on: HashMap<(Corner, u32, u32), u8> = HashMap::new();
        for (&own, outlines) in &bounds {
            for outline in outlines {
                for (i, edge) in outline.iter().enumerate() {
                    if edge.other < FANNED && outline[(i + outline.len() - 1) % outline.len()].other == edge.other && slit(edge) {
                        *goes_on.entry(pair(edge.from, own, edge.other)).or_default() += 1;
                    }
                }
            }
        }
        // Every outline thinned, and each stretch of one between two corners
        // kept: the way it goes from either, by that corner and the next
        // along the tiles' own edges, which name it alike from both sides.
        let mut rims: Vec<(u32, Vec<Vec<Corner>>)> = Vec::new();
        let mut walls: Vec<Stretch> = Vec::new();
        let mut ways: HashMap<(Corner, Corner), Vec2> = HashMap::new();
        for (&own, outlines) in &bounds {
            let mut loops: Vec<Vec<Corner>> = Vec::new();
            for outline in outlines {
                // It parts into stretches where what lies across changes.
                let n = outline.len();
                let parts = |i: usize| {
                    let edge = &outline[i];
                    edge.other != outline[(i + n - 1) % n].other || (edge.other < FANNED && slit(edge) && goes_on.get(&pair(edge.from, own, edge.other)).is_none_or(|&sides| sides < 2))
                };
                let joints: Vec<usize> = (0..n).filter(|&i| parts(i)).collect();
                let mut thinned: Vec<Corner> = Vec::new();
                let stretches: Vec<(usize, usize)> = if joints.is_empty() { vec![(0, n)] } else { (0..joints.len()).map(|j| (joints[j], (joints[(j + 1) % joints.len()] + n - joints[j] - 1) % n + 1)).collect() };
                for (from, len) in stretches {
                    let mut edges: Vec<Edge> = (0..len).map(|k| outline[(from + k) % n]).collect();
                    let mut end = outline[(from + len) % n].from;
                    if joints.is_empty() {
                        // A ring with one region across it starts where
                        // both sides agree: at its least corner.
                        let least = (0..len).min_by_key(|&k| edges[k].from).expect("a ring has corners");
                        edges.rotate_left(least);
                        end = edges[0].from;
                    }
                    let corners: Vec<Corner> = edges.iter().map(|edge| edge.from).chain([end]).collect();
                    let kept = thin(&corners, &place, &tolerance);
                    for pair in kept.windows(2) {
                        let (a, b) = (corners[pair[0]], corners[pair[1]]);
                        let way = place(b) - place(a);
                        ways.insert((a, corners[pair[0] + 1]), way);
                        ways.insert((b, corners[pair[1] - 1]), -way);
                        // A tile drawn as itself stands its own faces, and
                        // those of the regions beside it.
                        if edges[0].other < FANNED {
                            walls.push(Stretch { own, other: edges[0].other, from: a, to: b, first: edges[pair[0]], last: edges[pair[1] - 1] });
                        }
                    }
                    thinned.extend(kept[..kept.len() - 1].iter().map(|&k| corners[k]));
                }
                thinned.dedup();
                if thinned.len() >= 3 {
                    loops.push(thinned);
                }
            }
            if self.kind[own as usize] == Kind::Water || self.level[own as usize] > SEABED {
                rims.push((own, loops));
            }
        }

        // The rock at a corner as it is drawn: each column's between its
        // tiles and the rock over them, a region's all as high as its outline
        // stands there, and the faces between, a tile's own side where one of
        // the two is drawn as itself, else the stretch of outline between
        // their regions.
        let rocks: RefCell<HashMap<Corner, Rc<Rock>>> = RefCell::default();
        let rock_at = |corner: Corner| -> Rc<Rock> {
            if let Some(rock) = rocks.borrow().get(&corner) {
                return rock.clone();
            }
            let tiles = about(corner);
            let faces = std::array::from_fn(|n| {
                let ((q, r), (nq, nr)) = (tiles[n], tiles[(n + 1) % 3]);
                if at(q, r) == FANNED || at(nq, nr) == FANNED {
                    return Outline::new(Vec2::ZERO, bends(q, r)).toward((nq - q, nr - r)).map(|side| side.out);
                }
                // The edge between the two, from this corner on: round the
                // tile its inside lies to the left.
                let k = (0..6).find(|&k| CORNER_NEIGHBOURS[k][0] == (nq - q, nr - r))?;
                let end = |k: usize| corner_of((q, r), k % 6);
                let round = if end(k) == corner { *ways.get(&(corner, end(k + 1)))? } else { -*ways.get(&(corner, end(k)))? };
                Vec2::new(round.y, -round.x).try_normalize()
            });
            let stands = |pane: usize| rock_y(if shown[pane] < FANNED { of(corner, shown[pane]) } else { pane }, corner);
            let spans = tiles.map(|(q, r)| {
                if !inside(q, r) {
                    return Vec::new();
                }
                let mut spans: Vec<(f32, f32)> = skin.tiles_of((q, r)).map(|(tile, _)| (f32::NEG_INFINITY, stands(tile))).collect();
                for (span, (_, roof)) in spans.iter_mut().zip(skin.tiles_of((q, r)).skip(1)) {
                    span.0 = roof.map_or(f32::NEG_INFINITY, stands);
                }
                spans
            });
            let rock = Rc::new(Rock { spans, faces });
            rocks.borrow_mut().insert(corner, rock.clone());
            rock
        };

        for &Stretch { own, other, from, to, first, last } in &walls {
            let kind = self.kind[own as usize];
            let (near, far) = (first.pane, skin.across(first.pane, first.side).expect("a region is inside"));
            // Between a roof and what stands under or over it a face stands
            // where the tiles have it, though the two be drawn nearer.
            if (kind == Kind::Roof) != (self.kind[other as usize] == Kind::Roof) && skin.level(near) < skin.level(far) {
                continue;
            }
            let top = |corner: Corner| place(corner).extend(top_y(of(corner, own), corner)).xzy();
            // Water falls to what it meets across, past any hollow in the
            // rock it falls down; and rock ends on rock.
            let foot = |corner: Corner, edge: Edge| {
                if kind != Kind::Water {
                    return rock_y(of(corner, other), corner);
                }
                let ((q, r), (dq, dr)) = (skin.tile(edge.pane), CORNER_NEIGHBOURS[edge.side][0]);
                top_y(afloat(edge.pane, (q + dq, r + dr)).expect("a region is inside"), corner)
            };
            let (tops, feet) = ((top(from), top(to)), (foot(from, first), foot(to, last)));
            if kind == Kind::Water {
                out.water.wall(tops.0, tops.1, feet, false, 0.0, || Vec::from(WHOLE));
                continue;
            }
            let shut = if skin.open(near) || skin.open(far) { 0.0 } else { 1.0 };
            out.ground.wall(tops.0, tops.1, feet, kind == Kind::Roof, shut, || banded([(&rock_at(from), feet.0.min(tops.0.y), tops.0.y), (&rock_at(to), feet.1.min(tops.1.y), tops.1.y)]));
        }

        // The regions' tops, and the way each region faces at each corner
        // of its own.
        let mut corners: Vec<(u32, Corner, usize)> = Vec::new();
        let mut facings: HashMap<(Corner, u32), Vec3> = HashMap::new();
        for (own, loops) in rims {
            let kind = self.kind[own as usize];
            let into = if kind == Kind::Water { &mut out.water } else { &mut out.ground };
            let first = into.positions.len();
            let top = into.top(loops, |corner| place(corner).extend(top_y(of(corner, own), corner)).xzy(), kind);
            // A roof looks straight down, as the tiles' does.
            if kind == Kind::Roof {
                continue;
            }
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
            let water = self.kind[own as usize] == Kind::Water;
            let pane = of(corner, own);
            let feet = if water { skin.water(pane).map_or(0, |water| water.z - 1) } else { skin.ground(pane).map_or(SEABED, |ground| ground.z) };
            let tiles = others(corner, skin.tile(pane));
            let [a, b] = tiles.map(|tile| skin.met(tile, feet));
            let panes = [Some(pane), a, b];
            let stands = panes.map(|pane| pane.and_then(|pane| if water { water_of(pane) } else { ground_of(pane) }));
            let walks = tile_walks(stands);
            let [with_a, with_b] = joined(walks);
            let mut beside = vec![own];
            beside.extend([(with_a, a), (with_b, b)].into_iter().filter(|&(with, _)| with).filter_map(|(_, pane)| Some(shown[pane?])));
            beside.sort_unstable();
            beside.dedup();
            let facing = if !beside.contains(&FANNED) {
                beside.iter().filter_map(|&region| facings.get(&(corner, region)).filter(|_| (self.kind[region as usize] == Kind::Water) == water)).sum()
            } else if water {
                Vec3::Y
            } else {
                let y = ground_y(pane, corner);
                let of = [skin.tile(pane), tiles[0], tiles[1]];
                let centres = std::array::from_fn(|n| spot(of[n].0, of[n].1).extend(stands[n].map_or(y, |ground| height_y(ground.above(0)))).xzy());
                own_corner_normal(centres, walks, y)
            };
            let into = if water { &mut out.water } else { &mut out.ground };
            into.normals[vertex] = facing.normalize_or(Vec3::Y).to_array();
        }

        // Round the tiles' edge, each tile as the tile mesh draws it, and
        // over what is wet its water, solid, with no face of the bed's in the
        // plane that falls down; and the faces of the regions beside them that
        // stand toward them, which their outlines leave, with the bed of what
        // is wet there, which a bank slopes down to.
        let ground = |q: i32, r: i32| Some(self.ground_at(q, r).unwrap_or(Ground::level(SEABED)));
        let hollow = |q: i32, r: i32| skin.under((q, r));
        let rock = |tile: (i32, i32), k: usize| rock_at(corner_of(tile, k));
        let mut fans = Tiles::new(summary_lattice(0), qrz::Qrz { q: 0, r: 0, z: 0 }, 0.0, &ground, &hollow, bends);
        fans.rock = Some(&rock);
        let mut toward: BTreeMap<(i32, i32), (bool, [bool; 6])> = BTreeMap::new();
        for (q, r) in skin.tiles().filter(|&(q, r)| at(q, r) == FANNED) {
            toward.insert((q, r), (true, std::array::from_fn(|k| inside(q + CORNER_NEIGHBOURS[k][0].0, r + CORNER_NEIGHBOURS[k][0].1))));
            for k in 0..6 {
                let (dq, dr) = CORNER_NEIGHBOURS[k][0];
                if at(q + dq, r + dr) < FANNED {
                    toward.entry((q + dq, r + dr)).or_insert((false, [false; 6])).1[(k + 3) % 6] = true;
                }
            }
        }
        for (&tile, &(tops, toward)) in &toward {
            for (nth, (pane, _)) in skin.tiles_of(tile).enumerate() {
                let stands = skin.ground(pane).is_some_and(|ground| ground.z > SEABED);
                let parts = Parts { ground: stands && (tops || wet(pane)), roof: tops, faces: stands && !wet(pane), toward };
                match nth {
                    0 => fans.open(tile, parts),
                    nth => fans.under(tile, nth - 1, parts),
                }
                .expect("every tile about it is read, or sea");
                if !wet(pane) {
                    continue;
                }
                let corner = |k: usize| corner_of(tile, k % 6);
                let rim: [Vec3; 6] = std::array::from_fn(|k| place(corner(k)).extend(water_y(pane, corner(k))).xzy());
                if tops {
                    let water = skin.water(pane).expect("it is wet");
                    out.water.fan(spot(tile.0, tile.1).extend(height_y(water_under(water.above(0), 0.0))).xzy(), rim);
                }
                for k in (0..6).filter(|&k| toward[k]) {
                    let (dq, dr) = CORNER_NEIGHBOURS[k][0];
                    let foot = afloat(pane, (tile.0 + dq, tile.1 + dr)).expect("the tile across is inside");
                    out.water.wall(rim[k], rim[(k + 1) % 6], (top_y(foot, corner(k)), top_y(foot, corner(k + 1))), false, 0.0, || Vec::from(WHOLE));
                }
            }
        }
        let fans = fans.built;
        let base = out.ground.positions.len() as u32;
        out.ground.falls.extend(std::iter::repeat_n([0.0; 2], fans.positions.len()));
        out.ground.positions.extend(fans.positions);
        out.ground.normals.extend(fans.normals);
        out.ground.shut.extend(fans.shut);
        out.ground.indices.extend(fans.indices.into_iter().map(|i| base + i));
        out.ground.faces.extend(fans.faces.into_iter().map(|i| base + i));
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
    /// not say. The face under the edge of a roof is seen from the roof's own
    /// side, `inward`. The sky is shut out of it by `shut`.
    fn wall(&mut self, a: Vec3, b: Vec3, across: (f32, f32), inward: bool, shut: f32, bands: impl FnOnce() -> Vec<Band>) {
        if a.y <= across.0 + 1e-4 && b.y <= across.1 + 1e-4 {
            return;
        }
        let n = (b - a).with_y(0.0).cross(Vec3::NEG_Y).normalize_or_zero() * if inward { -1.0 } else { 1.0 };
        let (low_a, low_b) = (across.0.min(a.y), across.1.min(b.y));
        for band in bands() {
            let base = self.positions.len() as u32;
            let looks = band.looks.map(|looks| looks.map_or(n, |way| way.extend(0.0).xzy()).to_array());
            for (top, low, share, looks) in [(a, low_a, band.to, looks[0]), (b, low_b, band.to, looks[1]), (b, low_b, band.from, looks[1]), (a, low_a, band.from, looks[0])] {
                self.positions.push([top.x, low + (top.y - low) * share, top.z]);
                self.normals.push(looks);
                self.falls.push([1.0 - share, top.y - low]);
                self.shut.push(shut);
            }
            self.faces.extend(if inward { [0, 2, 1, 0, 3, 2] } else { [0, 1, 2, 0, 2, 3] }.map(|i| base + i));
        }
    }

    /// A tile's own water: the six triangles about its middle through its
    /// corners, counted round it.
    fn fan(&mut self, centre: Vec3, rim: [Vec3; 6]) {
        let base = self.positions.len() as u32;
        self.positions.push(centre.to_array());
        self.positions.extend(rim.map(|p| p.to_array()));
        self.normals.extend([Vec3::Y.to_array(); 7]);
        self.falls.extend([[0.0; 2]; 7]);
        self.shut.extend([0.0; 7]);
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
    /// It is laid facing up, and a roof down.
    fn top(&mut self, loops: Vec<Vec<Corner>>, stand: impl Fn(Corner) -> Vec3, kind: Kind) -> Vec<(Corner, Vec3)> {
        let down = kind == Kind::Roof;
        let shut = if matches!(kind, Kind::Floor | Kind::Roof) { 1.0 } else { 0.0 };
        let mut laid = Vec::new();
        let area = |ring: &[(Corner, Vec3)]| (0..ring.len()).map(|i| ring[i].1.xz().perp_dot(ring[(i + 1) % ring.len()].1.xz())).sum::<f32>();
        let within = |p: Vec2, ring: &[(Corner, Vec3)]| {
            (0..ring.len()).filter(|&i| {
                let (a, b) = (ring[i].1.xz(), ring[(i + 1) % ring.len()].1.xz());
                (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x)
            }).count() % 2 == 1
        };
        let stood = loops.into_iter().map(|ring| ring.into_iter().map(|corner| (corner, stand(corner))).collect::<Vec<_>>());
        // A slit in the region opens no hole in it.
        let stood = stood.filter(|ring| area(ring).abs() > 1e-3);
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
            self.shut.extend(std::iter::repeat_n(shut, points.len()));
            let mut facings = vec![Vec3::ZERO; points.len()];
            for t in triangles.chunks_exact(3) {
                let (a, b, c) = (points[t[0]].1, points[t[1]].1, points[t[2]].1);
                let facing = (b - a).cross(c - a);
                let order = if (facing.y > 0.0) != down { [t[0], t[1], t[2]] } else { [t[0], t[2], t[1]] };
                for i in order {
                    facings[i] += facing * facing.y.signum();
                }
                self.indices.extend(order.map(|i| (base + i) as u32));
            }
            self.normals.extend(std::iter::repeat_n(if down { Vec3::NEG_Y } else { Vec3::Y }.to_array(), points.len()));
            laid.extend(points.iter().map(|&(corner, _)| corner).zip(facings));
        }
        laid
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::summary_mesh::cell_fan;

    fn hex_distance(q: i32, r: i32) -> i32 {
        q.abs().max(r.abs()).max((q + r).abs())
    }

    /// No corner bent.
    fn straight(_: i32, _: i32) -> Bends {
        Bends::default()
    }

    /// Ground, with the water over it, as columns with nothing hollow.
    fn solid(land: impl Fn(i32, i32) -> Option<(Ground, Option<Ground>)>) -> impl Fn(i32, i32) -> Option<Column> {
        move |q, r| land(q, r).map(|(ground, water)| Column { ground, water, under: Vec::new() })
    }

    /// Broken ground, some of it hollow, some of that twice over: cliffs,
    /// halls, bridges and shelves, everything a face apart or level.
    fn hollowed(seed: i32) -> impl Fn(i32, i32) -> Option<Column> {
        move |q, r| {
            let drawn = |of: i32, wide: i32| crate::outline::bent::drawn(q.div_euclid(wide), r.div_euclid(wide), seed * 8 + of) as usize;
            let top = [3, 12, 24, 36][drawn(0, 3) % 4];
            let floor = |z: i32, roof: i32| Floor { ground: Ground::level(z), roof: Ground::level(roof), water: None };
            let under = match (top, drawn(1, 2) % 4) {
                (24, 0) => vec![floor(3, 12)],
                (24, 1) => vec![floor(12, 21)],
                (24, 2) => vec![floor(3, 21)],
                (36, 0) => vec![floor(12, 30)],
                (36, 1) => vec![floor(24, 33), floor(3, 12)],
                (36, 2) => vec![floor(3, 24)],
                _ => Vec::new(),
            };
            (hex_distance(q, r) <= 9).then_some(Column { ground: Ground::level(top), water: None, under })
        }
    }

    /// A ground is held as it stands, over the sea and under it.
    #[test]
    fn a_ground_packed_is_the_ground_it_was() {
        assert_eq!(Packed::of(None).ground(), None);
        for ground in [-40, -1, 0, 1, 700].into_iter().flat_map(|z| (i8::MIN..=i8::MAX).map(move |fine| Ground { z, fine })) {
            assert_eq!(Packed::of(Some(ground)).ground(), Some(ground));
        }
    }

    /// Whether a column is rock at a height, in levels.
    fn rock(column: &Option<Column>, z: f32) -> bool {
        let Some(column) = column else { return z < SEABED as f32 };
        z < column.ground.z as f32 && !column.under.iter().any(|floor| z > floor.ground.z as f32 && z < floor.roof.z as f32)
    }

    /// Every edge of the rock's skin has two panes, each across it from the
    /// other, and what stands between the two is a face of the rock.
    #[test]
    fn each_edge_of_the_skin_has_two_panes() {
        let mut hollow = 0;
        for seed in 0..20 {
            let skin = Skin::read(12, hollowed(seed));
            for pane in 0..skin.ground.len() {
                for k in 0..6 {
                    let Some(there) = skin.across(pane, k) else { continue };
                    let back = if skin.tile(there) == skin.tile(pane) { k } else { (k + 3) % 6 };
                    assert_eq!(skin.across(there, back), Some(pane), "from {pane} over {k} to {there} and not back, {seed}");
                    hollow += (!skin.open(pane)) as usize;
                }
            }
        }
        assert!(hollow > 1000, "{hollow} edges of what is hollow");
    }

    /// A hollow is seen from afar while it is wider than the tolerance, dark
    /// under its roof and open at its mouth, and past that the rock is drawn
    /// as if nothing were hollow there.
    #[test]
    fn a_hollow_is_closed_once_it_is_too_small_to_tell() {
        let hall = |q: i32, r: i32| {
            let under = if q.abs() <= 3 && (-12..=3).contains(&r) { vec![Floor { ground: Ground::level(4), roof: Ground::level(14), water: None }] } else { Vec::new() };
            (hex_distance(q, r) <= 20).then(|| if r < -8 { Column { ground: Ground::level(4), water: None, under: Vec::new() } } else { Column { ground: Ground::level(24), water: None, under } })
        };
        let rock = |q: i32, r: i32| hall(q, r).map(|column| Column { under: Vec::new(), ..column });
        let drawn = |ranked: &Ranked, off: f32| ranked.mesh(Vec2::new(0.0, -off), 0.002, (0.0, 0.0), &straight, &[]).ground;
        let (hollow, solid) = (rank(24, hall), rank(24, rock));
        let near = drawn(&hollow, 1500.0);
        let down = |ground: &Surface| ground.normals.iter().filter(|n| n[1] < -0.5).count();
        assert!(down(&near) > 0, "no roof");
        // Dark under the roof, and nowhere over it
        assert!(near.positions.iter().zip(&near.shut).all(|(p, &shut)| shut == 0.0 || p[1] <= height_y(14.0) + 1e-3));
        assert!(near.shut.iter().any(|&shut| shut == 1.0));
        // Into the mouth, level with it, there is nothing until the back wall
        let into = passes(&near, Vec3::new(0.1, height_y(9.0), spot(0, -14).y), Vec3::Z * 60.0);
        assert!(!into.is_empty() && into[0].0 * 60.0 > (spot(0, 3) - spot(0, -14)).length(), "the mouth is shut: {into:?}");
        let (far, shut) = (drawn(&hollow, 20_000.0), drawn(&solid, 20_000.0));
        assert_eq!((far.positions, far.normals), (shut.positions, shut.normals));
    }

    /// Where a line from `from` the way `along` passes a surface: how far on,
    /// and whether it comes out of the rock there.
    fn passes(surface: &Surface, from: Vec3, along: Vec3) -> Vec<(f32, bool)> {
        let mut hits: Vec<(f32, bool)> = Vec::new();
        for t in surface.indices.chunks_exact(3).chain(surface.faces.chunks_exact(3)) {
            let [a, b, c] = [0, 1, 2].map(|i| Vec3::from_array(surface.positions[t[i] as usize]));
            let (ab, ac) = (b - a, c - a);
            let n = ab.cross(ac);
            let toward = -along.dot(n);
            if toward.abs() < 1e-9 {
                continue;
            }
            let (off, across) = (from - a, (from - a).cross(-along));
            let (far, v, w) = (off.dot(n) / toward, ac.dot(across) / -toward, -ab.dot(across) / -toward);
            if v >= 0.0 && w >= 0.0 && v + w <= 1.0 && far > 0.0 && far < 1.0 {
                hits.push((far, toward < 0.0));
            }
        }
        hits.sort_by(|a, b| a.0.total_cmp(&b.0));
        hits
    }

    /// The far ground is the skin of the tiles' rock and nothing else,
    /// whether the tiles are drawn each as itself or as regions: straight
    /// down over each tile lie its ground, its floors and the rock over
    /// them, and between two tiles beside each other stands a face at every
    /// height one of them is rock and the other air, looking into the air,
    /// and none elsewhere.
    #[test]
    fn the_far_ground_is_the_skin_of_the_rock() {
        for (seed, strip) in (0..6).flat_map(|seed| [(seed, 0.0), (seed, 100.0), (seed, 8.0)]) {
            let columns = hollowed(seed);
            let ranked = rank(12, hollowed(seed));
            let ground = ranked.mesh(Vec2::ZERO, 0.0, (0.0, strip), &straight, &[]).ground;
            assert_eq!([ground.normals.len(), ground.shut.len(), ground.falls.len()], [ground.positions.len(); 3]);
            for (q, r) in (-9..=9).flat_map(|q| (-9..=9).map(move |r| (q, r))).filter(|&(q, r)| hex_distance(q, r) <= 9) {
                let own = columns(q, r);
                // Off the middle, where the triangles of a fan meet.
                let at = (spot(q, r) + Vec2::new(0.11, 0.07)).extend(0.0).xzy();
                let column = own.as_ref().expect("land");
                assert_eq!(ranked.highest_roof(q, r), column.under.first().map(|floor| floor.roof));
                let mut lies = vec![(column.ground.z, false)];
                lies.extend(column.under.iter().flat_map(|floor| [(floor.roof.z, true), (floor.ground.z, false)]));
                let (high, deep) = (height_y(50.0), height_y(50.0) - height_y(-0.5));
                let down: Vec<(i32, bool)> = passes(&ground, at + Vec3::Y * high, Vec3::NEG_Y * deep).into_iter().map(|(far, out)| (((high - far * deep) / RISE - 1.0).round() as i32, out)).collect();
                assert_eq!(down, lies, "under ({q}, {r}), {seed}, {strip}");
                for k in 0..3 {
                    let (dq, dr) = CORNER_NEIGHBOURS[k][0];
                    let beside = columns(q + dq, r + dr);
                    for z in (0..12).map(|n| 3.0 * n as f32 + 1.5) {
                        let across = passes(&ground, at.with_y(height_y(z)), (spot(q + dq, r + dr) - spot(q, r)).extend(0.0).xzy());
                        let faces: Vec<bool> = across.into_iter().map(|(_, out)| out).collect();
                        let stands = if rock(&own, z) == rock(&beside, z) { vec![] } else { vec![rock(&own, z)] };
                        assert_eq!(faces, stands, "from ({q}, {r}) over {k} at {z}, {seed}, {strip}");
                    }
                }
            }
        }
    }

    /// From afar, where regions have gone into each other and outlines are
    /// thinned, the skin has no gap and nothing of it is drawn twice: a line
    /// straight down goes into rock once more than it comes out, and where
    /// nothing is thinned, in and out by turns. Far enough off that a shelf
    /// is no wider than the tolerance its two sides may be thinned across each
    /// other, and a line in a thousand falls there.
    #[test]
    fn the_skin_is_whole_from_afar() {
        // Hollow ground on a plain, the tiles of each stretch a walk apart or
        // less.
        let uneven = |seed: i32| {
            let columns = hollowed(seed);
            move |q: i32, r: i32| {
                let plain = (hex_distance(q, r) <= 20).then_some(Column { ground: Ground::level(1), water: None, under: Vec::new() });
                columns(q, r).or(plain).map(|column| {
                    let by = |ground: Ground, of: i32| Ground::level(ground.z + (crate::outline::bent::drawn(q, r, seed * 8 + of) % 2));
                    Column { ground: by(column.ground, 4), under: column.under.iter().map(|floor| Floor { ground: by(floor.ground, 5), roof: by(floor.roof, 6), water: None }).collect(), water: None }
                })
            }
        };
        let (mut rays, mut under, mut crossed, mut regions) = (0, 0, 0, [0; 3]);
        for seed in 0..12 {
            let ranked = rank(22, uneven(seed));
            for (n, off) in [0.0, 500.0, 1500.0].into_iter().enumerate() {
                let relief = ranked.mesh(Vec2::new(off, 0.0), 0.002, (0.0, 0.0), &straight, &[]);
                regions[n] += relief.regions;
                for (x, z) in (-24..=24).flat_map(|x| (-24..=24).map(move |z| (x, z))) {
                    let from = Vec3::new(x as f32 * 0.531 + 0.017, height_y(60.0), z as f32 * 0.547 + 0.023);
                    let down = passes(&relief.ground, from, Vec3::NEG_Y * (height_y(60.0) - height_y(-3.0)));
                    rays += 1;
                    under += (down.len() > 1) as usize;
                    let out = down.iter().filter(|&&(_, out)| out).count();
                    let whole = down.len() == 2 * out + 1;
                    crossed += !whole as usize;
                    assert!(n == 2 || whole, "at {from} from {off}: {down:?}, {seed}");
                    assert!(n > 0 || down.iter().enumerate().all(|(i, &(_, out))| out == (i % 2 == 1)), "at {from}: {down:?}, {seed}");
                }
            }
        }
        assert!(crossed * 1000 < rays, "{crossed} of {rays} fall where there is a gap");
        assert!(under * 10 > rays && regions[2] < regions[0] / 2, "{under} of {rays} over what is hollow, in {regions:?} regions");
    }

    fn tops(surface: &Surface) -> Vec<Vec3> {
        surface.positions.iter().zip(&surface.normals).filter(|(_, n)| n[1] > 0.5).map(|(p, _)| Vec3::from_array(*p)).collect()
    }

    /// A level plateau in the sea is one top at its own height with a
    /// wall round it, however far the eye: a flat region costs a few
    /// triangles at any distance and stands where its tiles do.
    #[test]
    fn a_plateau_is_a_level_top_within_its_outline() {
        let ranked = rank(24, solid(|q, r| (hex_distance(q, r) <= 12).then_some((Ground::level(5), None))));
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
        let ranked = rank(24, solid(|q, r| (hex_distance(q, r) <= 12).then_some((Ground::level(level(q, r)), None))));
        let standing = [((0, 0), Foothold::Open), ((6, 0), Foothold::Open)];
        assert_eq!(ranked.mesh(Vec2::ZERO, 0.002, (0.0, 0.0), &straight, &standing).raised, [0.0, 0.0]);
        let far = ranked.mesh(Vec2::new(4000.0, 0.0), 0.002, (0.0, 0.0), &straight, &standing);
        let drawn: Vec<f32> = tops(&far.ground).iter().map(|p| p.y).filter(|&y| y > height_y(1.0)).collect();
        for (&((q, r), _), raised) in standing.iter().zip(&far.raised) {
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
        let ranked = rank(40, solid(ramp));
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

    /// No region is told by the ground of another far from it. A short ramp
    /// has a long low spit going on from its head and a mesa at the end of
    /// that, as high as the ramp would come to if it ran on so far: the mesa
    /// stands over the spit by its cliff from afar, and no ground slopes from
    /// the one to the other.
    #[test]
    fn a_mesa_keeps_its_cliff_whatever_slopes_toward_it() {
        let land = |q: i32, r: i32| match q {
            0..=29 if r.abs() <= 5 => Some((Ground::level(10 + q / 3), None)),
            30..=89 if r.abs() <= 1 => Some((Ground::level(8), None)),
            90..=100 if r.abs() <= 5 => Some((Ground::level(41), None)),
            _ => None,
        };
        let ground = rank(112, solid(land)).mesh(Vec2::new(0.0, -3000.0), 0.002, (0.0, 0.0), &straight, &[]).ground;
        for t in ground.indices.chunks_exact(3) {
            let [a, b, c] = [0, 1, 2].map(|i| Vec3::from_array(ground.positions[t[i] as usize]));
            assert!((b - a).cross(c - a).normalize_or_zero().y > 0.7, "the ground slopes from {a} to {b} and {c}");
        }
        let tall = ground.falls.iter().zip(&ground.positions).filter(|(_, p)| p[1] > height_y(40.0)).map(|(fall, _)| fall[1]).fold(0.0, f32::max);
        assert!(tall > 18.0 * RISE, "the mesa's cliff is {tall}");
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
        let ranked = rank(24, solid(river));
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
        let ranked = rank(26, solid(land));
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
        let ranked = rank(26, solid(land));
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
                    // A bank a walk from the bed slopes down to it, and no
                    // face closes what would open between the two.
                    let fan = cell_fan(&lattice, (q, r), bends(q, r), qrz::Qrz { q: 0, r: 0, z: 0 }, ground).expect("every tile about it is read");
                    assert!(drawn(&relief.ground, fan.outline.middle.extend(fan.centre_y).xzy()), "no bed at ({q}, {r})");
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
