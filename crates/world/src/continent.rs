//! Where the islands lie, and what the coast of each is.
//!
//! The cells are parted into regions, and the islands of one are a **continent**
//! ([`Continent`]): a few cells of the region hold an island each, every one a cell
//! beside one that does, so a continent is one piece with a shape of its own and the
//! rest of the region is open sea.
//!
//! **An island's outline is finished before anything is drawn on it.** Each is grown to
//! a shape of its own with no regard to any other ([`crate::compose::Plan`]). Then those
//! of a region are pulled together toward its middle, all by one share of how far off
//! they lie, and where two come to meet each gives way to the other: their coasts reach
//! for each other as the areas of one island do, and a place both would have is that
//! one's it lies further inside, with a strait left between them. So two that meet fit
//! each other, and none comes nearer another than a strait.
//!
//! **No island leaves its region**, its shallows with it, however its seat strays and
//! however it is grown: that is what the cells are as wide as they are for. So a wide sea
//! lies between any two continents, and the island a tile is of is one of its own region's.
//!
//! All of it is told from the world's seed and a region alone. What is drawn on an
//! island, how it is solved and what water it has are its own, and no other's.

use std::collections::HashMap;

use common::exact::Exact;
use common::HexLattice;

use crate::compose::{about, between, coastline, crossing, evenly, Outline, Plan, Way, SPANS};
use crate::island::{draw, seat, shored, STRAIT};
use crate::noise::{hash_channel_f64, simplex_2d};
use crate::{hex_to_world, world_to_hex, CellId};

/// How many rings of cells about its middle one a region is.
const RINGS: u32 = 2;

/// How many of a region's cells hold an island, fewest and one past the most.
const MANY: [f64; 2] = [7.0, 17.0];

/// What share of how far it lay from its region's middle an island is pulled in to.
const PULLED: f64 = 0.75;

/// How far the furthest coast of an island lies from its middle as it is grown, in tiles.
const LARGE: f64 = 345.0;

/// How much further off than a coast's own land another's may lie for the one to reach for
/// it, in tiles.
const REACHES: f64 = 160.0;

/// How much wider than [`STRAIT`] the water between two islands is at the most, in tiles, and
/// over how many that turns.
const WIDER: f64 = 36.0;
const TURNS: f64 = 420.0;

/// How many tiles apart the places are a finished coast is looked for at, and how far past
/// its grown one.
const LOOKED: f64 = 8.0;
const PAST: f64 = 40.0;

/// The side of the squares an island is found by, in tiles, and how far off its coast the sea
/// is still its own: past where its floor has fallen as deep as it goes.
const PLOT: f64 = 32.0;
const OFFSHORE: f64 = 44.0;

/// An island of a continent: its cell, the tile its middle stands on and its outline from there.
pub struct Isle {
    pub cell: CellId,
    pub centre: (i32, i32),
    pub(crate) outline: Outline,
}

/// Where a bridge may stand between two islands of a continent: which of its islands they are,
/// the earlier first, and the middle of the landing each has for it, from its island's own and
/// on the world's plane.
pub(crate) struct Lands {
    pub of: [usize; 2],
    pub at: [(f64, f64); 2],
    pub ends: [(f64, f64); 2],
}

impl Lands {
    /// Whether a place may lie within `far` tiles of the line between the two: told by the box
    /// about them, so of most places at no cost.
    pub fn near(&self, (x, y): (f64, f64), far: f64) -> bool {
        let [a, b] = self.ends;
        x >= a.0.min(b.0) - far && x <= a.0.max(b.0) + far && y >= a.1.min(b.1) - far && y <= a.1.max(b.1) + far
    }
}

/// The islands of a region of cells.
pub struct Continent {
    pub isles: Vec<Isle>,
    pub(crate) crossings: Vec<Lands>,
    /// Which of them a place may be the ground or the shallows of, by the square it lies in.
    plots: HashMap<(i32, i32), Vec<u8>>,
}

fn regions() -> HexLattice {
    HexLattice::new(RINGS)
}

/// The region a cell is of.
pub fn region(cell: CellId) -> CellId {
    regions().cell_id(cell.0, cell.1)
}

/// The cells of a `region` that hold an island.
fn held(region: CellId, draw: &mut impl FnMut() -> f64) -> Vec<CellId> {
    let (regions, middle) = (regions(), HexLattice::new(1));
    let (q, r) = regions.cell_center(region);
    let many = between(MANY, draw()) as usize;
    let first = middle.tiles_in_cell((0, 0)).nth((draw() * 7.0) as usize).expect("one of seven");
    let mut held = vec![(q + first.0, r + first.1)];
    while held.len() < many {
        let (of, way) = (held[(draw() * held.len() as f64) as usize], crate::island::DIRECTIONS[(draw() * 6.0) as usize]);
        let next = (of.0 + way.0, of.1 + way.1);
        if regions.cell_id(next.0, next.1) == region && !held.contains(&next) {
            held.push(next);
        }
    }
    held
}

/// How far inside the land of an island a place lies that lies `own` inside its grown coast and
/// `rest` inside the nearest other's, with `water` between the two.
fn given(own: f64, rest: f64, water: f64) -> f64 {
    let meets = ((REACHES - (own - rest).abs()) / REACHES).max(0.0);
    (own.max(rest) + REACHES * meets * meets / 4.0).min(own - rest - water)
}

impl Continent {
    /// The continent of a `region` of the cells of `lattice` under the world's `seed`.
    pub fn of(lattice: &HexLattice, region: CellId, seed: u64) -> Self {
        let mut channel = 1;
        let mut draw = || {
            channel += 1;
            hash_channel_f64(region.0 as i64, region.1 as i64, seed ^ draw::CONTINENT, channel)
        };
        let cells = held(region, &mut draw);
        let middle = regions().cell_center(region);
        let middle = lattice.cell_center(middle);
        let (mx, my) = hex_to_world(middle.0, middle.1);
        // Each as it is grown, where it is pulled to.
        let grown: Vec<(Plan, (f64, f64), Vec<(f64, f64)>)> = cells.iter().map(|&cell| {
            let at = seat(lattice, cell, seed);
            let (x, y) = hex_to_world(at.0, at.1);
            let (x, y) = (mx + (x - mx) * PULLED, my + (y - my) * PULLED);
            let (plan, coast) = Plan::of(&|channel| crate::island::drawn(cell, seed, channel));
            (plan, (x, y), evenly(&coast.into_iter().map(|(cx, cy)| (x + LARGE * cx, y + LARGE * cy)).collect::<Vec<_>>()))
        }).collect();
        let water = |x: f64, y: f64| {
            let wide = (0.5 + 0.7 * simplex_2d(x / TURNS, y / TURNS, seed ^ draw::CONTINENT)).clamp(0.0, 1.0);
            STRAIT + WIDER * wide * wide
        };
        let count = (2.0 * (LARGE + PAST) / LOOKED).ceil() as usize;
        let mut isles: Vec<Isle> = Vec::new();
        for (k, (plan, (x, y), coast)) in grown.iter().enumerate() {
            let place = |i: usize, j: usize| (x - LARGE - PAST + i as f64 * LOOKED, y - LARGE - PAST + j as f64 * LOOKED);
            let lent = |j: usize, (px, py): (f64, f64)| {
                let (_, (ox, oy), other) = &grown[j];
                ((px - ox).span(py - oy) < LARGE + 2.0 * REACHES).then(|| shored(other, (px, py)).0)
            };
            let deep = |at: (f64, f64)| {
                let rest = (0..grown.len()).filter(|&j| j != k).filter_map(|j| lent(j, at)).fold(f64::NEG_INFINITY, f64::max);
                given(shored(coast, at).0, rest.max(-1e6), water(at.0, at.1))
            };
            let deep: Vec<Vec<f64>> = (0..=count).map(|j| (0..=count).map(|i| deep(place(i, j))).collect()).collect();
            let shore = evenly(&coastline(&deep, |i, j| (x - LARGE - PAST + i * LOOKED, y - LARGE - PAST + j * LOOKED)));
            if shore.len() < 3 {
                continue;
            }
            let ((cx, cy), _) = about(&shore);
            let centre = world_to_hex(cx, cy);
            let (cx, cy) = hex_to_world(centre.0, centre.1);
            let shore: Vec<(f64, f64)> = shore.into_iter().map(|(sx, sy)| (sx - cx, sy - cy)).collect();
            let outline = Outline::of(plan.clone(), ((cx - x) / LARGE, (cy - y) / LARGE), LARGE, shore);
            isles.push(Isle { cell: cells[k], centre, outline });
        }
        // Those each may have a bridge to, by their places among them, and the way there.
        let near: Vec<Vec<(usize, Way)>> = (0..isles.len()).map(|k| {
            (0..isles.len()).filter(|&j| j != k).filter_map(|j| {
                let ((ax, ay), (bx, by)) = (hex_to_world(isles[k].centre.0, isles[k].centre.1), hex_to_world(isles[j].centre.0, isles[j].centre.1));
                let way = (bx - ax, by - ay);
                let (own, other) = (&isles[k].outline.shore, &isles[j].outline.shore);
                let apart = |from: &[(f64, f64)], to: &[(f64, f64)], (dx, dy): (f64, f64)| from.iter().map(|&(x, y)| -shored(to, (x - dx, y - dy)).0).fold(f64::INFINITY, f64::min);
                (way.0.span(way.1) < 2.0 * (LARGE + PAST) + SPANS && apart(own, other, way).min(apart(other, own, (-way.0, -way.1))) <= SPANS).then_some((j, way))
            }).collect()
        }).collect();
        let ways: Vec<Vec<Way>> = near.iter().map(|near| near.iter().map(|&(_, way)| way).collect()).collect();
        let crossings = near.iter().enumerate().flat_map(|(k, near)| near.iter().filter(move |&&(j, _)| j > k).map(move |&(j, way)| (k, j, way))).filter_map(|(k, j, way)| {
            let at = crossing((&isles[k].outline, &ways[k]), way, (&isles[j].outline, &ways[j]), (-way.0, -way.1))?;
            let ends = [(k, at[0]), (j, at[1])].map(|(isle, (x, y))| {
                let (cx, cy) = hex_to_world(isles[isle].centre.0, isles[isle].centre.1);
                (cx + x, cy + y)
            });
            Some(Lands { of: [k, j], at, ends })
        }).collect();
        let mut plots: HashMap<(i32, i32), Vec<u8>> = HashMap::new();
        for (k, isle) in isles.iter().enumerate() {
            let (cx, cy) = hex_to_world(isle.centre.0, isle.centre.1);
            let ((ax, ay), wide) = about(&isle.outline.shore);
            let reach = wide + OFFSHORE + PLOT;
            let span = |at: f64| ((at - reach) / PLOT).floor() as i32..=((at + reach) / PLOT).floor() as i32;
            for (i, j) in span(cx + ax).flat_map(|i| span(cy + ay).map(move |j| (i, j))) {
                let (x, y) = ((i as f64 + 0.5) * PLOT, (j as f64 + 0.5) * PLOT);
                if shored(&isle.outline.shore, (x - cx, y - cy)).0 > -(OFFSHORE + 0.71 * PLOT) {
                    plots.entry((i, j)).or_default().push(k as u8);
                }
            }
        }
        Continent { isles, crossings, plots }
    }

    /// The island of `cell`, by its place among them; none where that is open sea.
    pub fn isle(&self, cell: CellId) -> Option<usize> {
        self.isles.iter().position(|isle| isle.cell == cell)
    }

    /// The island whose coast a place of the world lies furthest inside, or nearest off: none
    /// where it is out at sea.
    pub fn at(&self, (x, y): (f64, f64)) -> Option<&Isle> {
        let by = self.plots.get(&((x / PLOT).floor() as i32, (y / PLOT).floor() as i32))?;
        if let [only] = by[..] {
            return Some(&self.isles[only as usize]);
        }
        let deep = |isle: &Isle| {
            let (cx, cy) = hex_to_world(isle.centre.0, isle.centre.1);
            shored(&isle.outline.shore, (x - cx, y - cy)).0
        };
        by.iter().map(|&k| &self.isles[k as usize]).map(|isle| (deep(isle), isle)).max_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, isle)| isle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::island::{ISLAND_CELL, JITTER};

    /// An island whose seat strayed the worst way, as wide as any may be all round, lies in its
    /// region with its shallows.
    #[test]
    fn no_island_can_leave_its_region() {
        let lattice = HexLattice::new(ISLAND_CELL);
        // How far past its grown coast one may reach for another's with a strait still between.
        let lent = (REACHES - STRAIT) * (REACHES - STRAIT) / (4.0 * REACHES);
        assert!(lent < PAST, "a coast is looked for {PAST} tiles out and may lie {lent}");
        let out = LARGE + lent + OFFSHORE;
        let astray = JITTER as i32;
        for cell in regions().tiles_in_cell((0, 0)) {
            let (q, r) = lattice.cell_center(cell);
            for (dq, dr) in [(astray, astray), (astray, -astray), (-astray, astray), (-astray, -astray)] {
                let (x, y) = hex_to_world(q + dq, r + dr);
                for turn in (0..720).map(|k| (k as f64 / 2.0).to_radians()) {
                    let (q, r) = world_to_hex(x * PULLED + out * turn.cos(), y * PULLED + out * turn.sin());
                    assert_eq!(region(lattice.cell_id(q, r)), (0, 0), "the island of {cell:?} may reach ({q}, {r})");
                }
            }
        }
    }
}
