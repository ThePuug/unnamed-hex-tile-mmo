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
}
