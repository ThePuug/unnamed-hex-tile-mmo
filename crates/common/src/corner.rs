//! The corner rule: where three cells meet, each cell's own height at the
//! corner. The cells are grouped by the walk between them
//! ([`walked`]): cells joined by walks, straight or through the
//! third, are one group and share one vertex, at the mean of what their
//! ground runs through, so ground lying in a plane is drawn as that plane.
//! Two cells in different groups stand apart at the corner, and the edge
//! between them carries a vertical face. So what is drawn as a slope is
//! what is walked, and what is drawn as a face is what is jumped or
//! refused: the mesh, the physics and every level's summary read this one
//! rule.

use crate::grid::walked;

/// Each sharing cell's surface at one corner, where the cells stand at
/// `level` on a lattice `w` tiles wide and their surfaces run through
/// `through`: the mean over the cell's group. None in `level` marks a
/// missing cell, which is in no group and whose value is NaN.
pub fn meet(level: [Option<i32>; 3], through: [f64; 3], w: u32) -> [f64; 3] {
    let walk = |a: usize, b: usize| matches!((level[a], level[b]), (Some(a), Some(b)) if walked(a, b, w));
    // Three cells make three pairs, and two walks among them join all three.
    let (ab, bc, ca) = (walk(0, 1), walk(1, 2), walk(2, 0));
    let all = ab as u8 + bc as u8 + ca as u8 >= 2;
    let pair = |x: usize, y: usize| match (x.min(y), x.max(y)) {
        (0, 1) => ab,
        (1, 2) => bc,
        _ => ca,
    };
    let grouped = |x: usize, y: usize| x == y || all || pair(x, y);
    std::array::from_fn(|x| {
        if level[x].is_none() {
            return f64::NAN;
        }
        let (sum, n) = (0..3).filter(|&y| level[y].is_some() && grouped(x, y)).fold((0.0, 0.0), |(sum, n), y| (sum + through[y], n + 1.0));
        sum / n
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn levels(l: [i32; 3]) -> [Option<i32>; 3] {
        l.map(Some)
    }

    /// Cells that meet share one height at the corner, and three in a plane
    /// meet on it: the corner is their centroid.
    #[test]
    fn cells_in_reach_meet_on_their_plane() {
        let met = meet(levels([10, 11, 11]), [10.4, 10.7, 11.3], 1);
        assert!(met.iter().all(|m| (m - 10.8).abs() < 1e-12), "{met:?}");
    }

    /// A face stands between two cells exactly where no walk joins them,
    /// straight or through the third, whatever the cells run through, and
    /// from either cell's side: the rule is the levels' alone.
    #[test]
    fn a_face_stands_between_groups_and_nowhere_else() {
        let cases = [[10, 10, 13], [10, 11, 14], [10, 13, 16], [10, 11, 11], [10, 11, 12], [10, 13, 13], [4, 4, 4]];
        for level in cases {
            for nudge in [[0.49, -0.5, 0.2], [-0.5, 0.49, -0.3], [0.0, 0.0, 0.0]] {
                let through = [0, 1, 2].map(|x| level[x] as f64 + nudge[x]);
                let met = meet(levels(level), through, 1);
                let joined = |a: usize, b: usize| {
                    let walk = |a: usize, b: usize| walked(level[a], level[b], 1);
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
        assert_eq!(meet(levels([10, 13, 16]), [10.2, 12.9, 16.4], 1), [10.2, 12.9, 16.4]);
        let met = meet([Some(10), None, Some(11)], [10.2, 99.0, 10.8], 1);
        assert!((met[0] - 10.5).abs() < 1e-12 && met[1].is_nan() && (met[2] - 10.5).abs() < 1e-12, "{met:?}");
    }

    /// On a lattice of wider cells a slope is still one surface and a
    /// plateau's edge still a face: cells as far apart as ground climbs
    /// across one meet, and cells a tall step apart do not.
    #[test]
    fn a_wider_level_keeps_slopes_and_faces() {
        let climb = (27 * crate::grid::CLIMB.0).div_ceil(crate::grid::CLIMB.1) as i32;
        let through = [0.0, climb as f64, 3.0 * climb as f64];
        let met = meet(levels([0, climb, 3 * climb]), through, 27);
        assert!((met[0] - met[1]).abs() < 1e-12 && (met[1] - met[2]).abs() > 1.0, "{met:?}");
    }
}
