//! The corner rule: where three cells meet, each cell's own height at the
//! corner. The cells are grouped by the walks between them: cells joined
//! by walks, straight or through the third, are one group and share one
//! vertex, at the mean of what their ground runs through, so ground lying
//! in a plane is drawn as that plane. Two cells in different groups stand
//! apart at the corner, and the edge between them carries a vertical face.
//! So what is drawn as a slope is what is walked, and what is drawn as a
//! face is what is jumped or refused: the mesh, the physics and every
//! far ground read this one rule. Between two tiles a walk is a level
//! ([`crate::grid::walked`]).
//!
//! And where a corner stands: at its hexagon's, or slid off it toward the
//! line of the cliff that goes by it ([`Bend`]).

/// Each sharing cell's surface at one corner, where their surfaces run
/// through `through` and `walk` says which pairs a walk joins: the first
/// and second, the second and third, the third and first. The mean over
/// the cell's group. None in `through` marks a missing cell, which is in
/// no group and whose value is NaN.
pub fn meet(through: [Option<f64>; 3], walk: [bool; 3]) -> [f64; 3] {
    let joins = |a: usize, b: usize, walk: bool| walk && through[a].is_some() && through[b].is_some();
    // Three cells make three pairs, and two walks among them join all three.
    let (ab, bc, ca) = (joins(0, 1, walk[0]), joins(1, 2, walk[1]), joins(2, 0, walk[2]));
    let all = ab as u8 + bc as u8 + ca as u8 >= 2;
    let pair = |x: usize, y: usize| match (x.min(y), x.max(y)) {
        (0, 1) => ab,
        (1, 2) => bc,
        _ => ca,
    };
    let grouped = |x: usize, y: usize| x == y || all || pair(x, y);
    std::array::from_fn(|x| {
        if through[x].is_none() {
            return f64::NAN;
        }
        let (sum, n) = (0..3).filter_map(|y| through[y].filter(|_| grouped(x, y))).fold((0.0, 0.0), |(sum, n), y| (sum + y, n + 1.0));
        sum / n
    })
}

/// The two tiles each corner of a tile is shared with, by where they lie
/// from it, the corners counted round it from the north-east: corner `i`
/// lies between the sides facing these two, and the side from corner `i`
/// to the next faces the first of them.
pub const CORNER_NEIGHBOURS: [[(i32, i32); 2]; 6] = [
    [(1, -1), (0, -1)], // NE: between the NE and N neighbours
    [(1, 0), (1, -1)],  // E:  SE and NE
    [(0, 1), (1, 0)],   // SE: S and SE
    [(-1, 1), (0, 1)],  // SW: SW and S
    [(-1, 0), (-1, 1)], // W:  NW and SW
    [(0, -1), (-1, 0)], // NW: N and NW
];

/// Which of the three tiles that meet at a corner, standing at `level`, a
/// cliff there parts from the other two: the one no walk joins to either
/// where a walk joins those, and where none joins any, the highest or the
/// lowest, whichever stands further off the one between. None where the
/// three are one surface.
pub fn parted(level: [i32; 3]) -> Option<usize> {
    let walk = [0, 1, 2].map(|k| crate::grid::walked(level[k], level[(k + 1) % 3]));
    match walk.iter().filter(|&&walk| walk).count() {
        0 => {
            let mut order = [0, 1, 2];
            order.sort_unstable_by_key(|&k| level[k]);
            let [low, mid, high] = order;
            Some(if level[high] - level[mid] >= level[mid] - level[low] { high } else { low })
        }
        1 => walk.iter().position(|&walk| walk).map(|k| (k + 2) % 3),
        _ => None,
    }
}

/// Where a tile's corner stands off its hexagon's, so that a cliff follows
/// the land and not the hexagons: slid along the line from the middle of
/// one of the three tiles that meet there out through the corner. That
/// tile is the one the cliff parts from the other two, so the side those
/// two share keeps its line, as far from the middle of one as of the
/// other, and a slope between them its heights.
///
/// Which tile it is, is told as the tile the corner is told of has it:
/// itself, or the first or the second of [`CORNER_NEIGHBOURS`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Bend(u8);

impl Bend {
    /// How many steps a corner slides either way, and how far that is, in
    /// tile radii. Two corners of one side may slide toward each other,
    /// so it is short of half a side, or a side would close.
    pub const STEPS: i32 = 31;
    pub const MOST: f32 = 0.45;

    /// The corner slid `by` steps out from the middle of `of`, the tile
    /// itself or one of the two it shares the corner with.
    pub fn slid(of: usize, by: i32) -> Self {
        assert!(of < 3 && by.abs() <= Self::STEPS, "a corner slid {by} from {of}");
        if by == 0 { Bend(0) } else { Bend((of as u8) << 6 | (by + Self::STEPS + 1) as u8) }
    }

    /// Which tile's middle it is slid from, as [`Bend::slid`] has it, and
    /// by how many steps out: the tile itself, by none, where it is not.
    pub fn told(self) -> (usize, i32) {
        if self.0 == 0 { (0, 0) } else { ((self.0 >> 6) as usize, (self.0 & 63) as i32 - Self::STEPS - 1) }
    }

    /// The same corner as each of the three tiles tells it, the one this
    /// is told of first, then those it shares it with in its order.
    pub fn from_each(self) -> [Bend; 3] {
        // Round a corner the tiles lie alike from each: the first of the
        // one's two is next after it, and the second next after that.
        let (of, by) = self.told();
        std::array::from_fn(|k| Bend::slid((of + 3 - k) % 3, by))
    }
}

/// Where each corner of a tile stands off its hexagon's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Bends(pub [Bend; 6]);

impl Bends {
    /// The tile's corners from its middle, in tile radii.
    pub fn corners(self) -> [(f32, f32); 6] {
        const HIGH: f32 = 0.866_025_4;
        const OUT: [(f32, f32); 6] = [(0.5, -HIGH), (1.0, 0.0), (0.5, HIGH), (-0.5, HIGH), (-1.0, 0.0), (-0.5, -HIGH)];
        std::array::from_fn(|i| {
            let (of, by) = self.0[i].told();
            // The lines out of the three middles through the corner lie a
            // third of a turn apart: the others' are the tile's own two
            // corners on.
            let (x, z) = OUT[i];
            let (dx, dz) = OUT[(i + [0, 4, 2][of]) % 6];
            let by = by as f32 * (Bend::MOST / Bend::STEPS as f32);
            (x + dx * by, z + dz * by)
        })
    }

    /// Whether every corner stands where its hexagon's does.
    pub fn is_none(self) -> bool {
        self == Bends::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grid::walked;

    /// The walks among three tiles standing at `level`.
    fn walks(level: [i32; 3]) -> [bool; 3] {
        [walked(level[0], level[1]), walked(level[1], level[2]), walked(level[2], level[0])]
    }

    /// Cells that meet share one height at the corner, and three in a plane
    /// meet on it: the corner is their centroid.
    #[test]
    fn cells_in_reach_meet_on_their_plane() {
        let met = meet([10.4, 10.7, 11.3].map(Some), walks([10, 11, 11]));
        assert!(met.iter().all(|m| (m - 10.8).abs() < 1e-12), "{met:?}");
    }

    /// A face stands between two cells exactly where no walk joins them,
    /// straight or through the third, whatever the cells run through, and
    /// from either cell's side: the rule is the walks' alone.
    #[test]
    fn a_face_stands_between_groups_and_nowhere_else() {
        let cases = [[10, 10, 13], [10, 11, 14], [10, 13, 16], [10, 11, 11], [10, 11, 12], [10, 13, 13], [4, 4, 4]];
        for level in cases {
            for nudge in [[0.49, -0.5, 0.2], [-0.5, 0.49, -0.3], [0.0, 0.0, 0.0]] {
                let through = [0, 1, 2].map(|x| level[x] as f64 + nudge[x]);
                let met = meet(through.map(Some), walks(level));
                let joined = |a: usize, b: usize| {
                    let walk = |a: usize, b: usize| walked(level[a], level[b]);
                    let c = 3 - a - b;
                    walk(a, b) || (walk(a, c) && walk(c, b))
                };
                for (a, b) in [(0, 1), (1, 2), (0, 2)] {
                    assert_eq!((met[a] - met[b]).abs() < 1e-12, joined(a, b), "{level:?} through {through:?}: {met:?}");
                }
            }
        }
    }

    /// A cell no walk joins to another keeps its own height, and a cell
    /// missing is in no group.
    #[test]
    fn a_cell_alone_keeps_its_own() {
        assert_eq!(meet([10.2, 12.9, 16.4].map(Some), walks([10, 13, 16])), [10.2, 12.9, 16.4]);
        let met = meet([Some(10.2), None, Some(10.8)], [true, true, true]);
        assert!((met[0] - 10.5).abs() < 1e-12 && met[1].is_nan() && (met[2] - 10.5).abs() < 1e-12, "{met:?}");
    }

    /// Cells a walk joins meet however far apart they stand, and cells
    /// none joins stand apart however near: the rule is the walks' alone.
    #[test]
    fn cells_meet_by_their_walks() {
        let met = meet([0.0, 16.0, 17.0].map(Some), [true, false, false]);
        assert!((met[0] - met[1]).abs() < 1e-12 && (met[1] - met[2]).abs() > 0.4, "{met:?}");
    }

    /// Where a tile's middle lies.
    fn middle((q, r): (i32, i32)) -> (f32, f32) {
        (1.5 * q as f32, 3f32.sqrt() * (r as f32 + q as f32 / 2.0))
    }

    /// The corner at `i` of a tile, however it is bent, is one place told
    /// from each of the three tiles that meet there, on the line out of
    /// the middle it is slid from.
    #[test]
    fn a_bent_corner_is_one_place_from_each_of_its_tiles() {
        for i in 0..6 {
            let tiles = [(0, 0), CORNER_NEIGHBOURS[i][0], CORNER_NEIGHBOURS[i][1]];
            for of in 0..3 {
                for by in [-Bend::STEPS, -7, 1, Bend::STEPS] {
                    let place = |tile: (i32, i32), k: usize, bend: Bend| {
                        let mut bends = Bends::default();
                        bends.0[k] = bend;
                        let ((x, z), (mx, mz)) = (bends.corners()[k], middle(tile));
                        (mx + x, mz + z)
                    };
                    let told = Bend::slid(of, by).from_each();
                    let own = place((0, 0), i, told[0]);
                    for t in 1..3 {
                        let from = |d: (i32, i32)| (d.0 - tiles[t].0, d.1 - tiles[t].1);
                        let k = (0..6).find(|&k| CORNER_NEIGHBOURS[k] == [from(tiles[(t + 1) % 3]), from(tiles[(t + 2) % 3])]).expect("the corner is the tile's, its others in turn");
                        let there = place(tiles[t], k, told[t]);
                        assert!((own.0 - there.0).hypot(own.1 - there.1) < 1e-5, "corner {i} slid {by} from {of}: {own:?} and {there:?}");
                    }
                    let ((mx, mz), (hx, hz)) = (middle(tiles[of]), place((0, 0), i, Bend::default()));
                    let (out, was) = ((own.0 - mx, own.1 - mz), (hx - mx, hz - mz));
                    assert!((out.0 * was.1 - out.1 * was.0).abs() < 1e-5, "corner {i} off the line it is slid along");
                    assert!((out.0.hypot(out.1) - 1.0 - by as f32 * Bend::MOST / Bend::STEPS as f32).abs() < 1e-5);
                }
            }
        }
    }

    /// Whatever its corners are bent by, a tile's middle lies inside it,
    /// each corner further round it than the last, and every side is
    /// crossed by the line to the middle of the tile it faces.
    #[test]
    fn a_bent_tile_keeps_its_middle_and_its_neighbours() {
        let slid: Vec<Bend> = (0..3).flat_map(|of| [-Bend::STEPS, Bend::STEPS].map(|by| Bend::slid(of, by))).chain([Bend::default()]).collect();
        for i in 0..6 {
            let j = (i + 1) % 6;
            for &a in &slid {
                for &b in &slid {
                    let mut bends = Bends::default();
                    (bends.0[i], bends.0[j]) = (a, b);
                    let corners = bends.corners();
                    let turn = |p: (f32, f32), q: (f32, f32)| p.0 * q.1 - p.1 * q.0;
                    assert!(turn(corners[i], corners[j]) > 0.08, "side {i} bent {a:?} and {b:?}: {corners:?}");
                    let toward = middle(CORNER_NEIGHBOURS[i][0]);
                    assert!(turn(corners[i], toward) > 0.0 && turn(toward, corners[j]) > 0.0, "side {i} bent {a:?} and {b:?} lies beside its neighbour");
                }
            }
        }
    }
}
