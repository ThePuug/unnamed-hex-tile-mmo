//! The terrain surface: one height function shared by the mesh builder and
//! physics, so what an entity stands on is what is drawn.
//!
//! A hex lattice at any scale carries one height per cell. Each cell renders
//! as a fan of six triangles from its centre to its six corners. A cell's
//! centre stands at the height its ground runs through
//! (`common::grid::Ground`), and its corner at its own value by the corner
//! rule (`common::corner`): the three cells meeting there are grouped by
//! the walk between them, a group shares one vertex at its mean, so ground
//! lying in a plane is drawn as it, and cells in different groups stand
//! apart, the edge between them a vertical face. Where a corner stands on
//! the ground is the tile's outline's to say (`crate::outline`): slid
//! toward the line of a cliff, so the face follows the land. What is walked is drawn
//! as a slope and what is jumped or refused as a cliff, in the mesh and
//! in physics alike.

use bevy::math::{Vec2, Vec3};

use common::corner::CORNER_NEIGHBOURS;
use common::grid::{Ground, RISE};

use crate::outline::{sector, Outline};

/// World Y of a surface at a lattice height: one step above the cell's z,
/// so a tile at z = 0 is walked on at `RISE`.
pub fn height_y(z: f32) -> f32 {
    (z + 1.0) * RISE
}

/// The lattice height, for [`height_y`], that water standing at the
/// z-level `w` is drawn at: half a step under its level, over the ground
/// it floods, and the sea, at zero, on its plane at the shore's ground.
pub fn water_z(w: i32) -> f32 {
    water_under(w as f32, 0.0)
}

/// The lattice height, for [`height_y`], that water whose surface runs
/// through `height` is drawn at, where the sea stands at `sea`: half a
/// step under it, as [`water_z`] draws a level, and never under the sea's
/// plane. Both in one frame, the world's or a tile's.
pub fn water_under(height: f32, sea: f32) -> f32 {
    (height - 0.5).max(sea)
}

/// A cell's own height at a corner from the cells meeting there, in z
/// units, the cell itself first: the corner rule's value, through the
/// heights the cells' ground runs through, where `walk` says which pairs
/// a walk joins, as [`common::corner::meet`] takes them. Without the cell
/// itself, the mean of those present ([`corner_z`]); None when none is
/// present.
pub fn own_corner_z(cells: [Option<Ground>; 3], walk: [bool; 3]) -> Option<f32> {
    let Some(own) = cells[0] else {
        // Without the tile itself, the others meet among themselves.
        return corner_z(cells);
    };
    // Measured from the cell's own level, so the sum keeps the fine steps
    // however high the ground stands.
    let through = cells.map(|c| c.map(|g| g.above(own.z) as f64));
    Some(own.z as f32 + common::corner::meet(through, walk)[0] as f32)
}

/// The walks among three tiles that meet at a corner, as
/// [`own_corner_z`] takes them: a pair walks where both are there and
/// stand a level apart or less.
pub fn tile_walks(tiles: [Option<Ground>; 3]) -> [bool; 3] {
    let walk = |a: usize, b: usize| matches!((tiles[a], tiles[b]), (Some(a), Some(b)) if common::grid::walked(a.z, b.z));
    [walk(0, 1), walk(1, 2), walk(2, 0)]
}

/// Whether the second and the third of three cells at a corner share the
/// first's ground there, by the `walks` among them ([`tile_walks`]): a walk
/// from it, or from the other that is.
pub fn joined([to_a, between, to_b]: [bool; 3]) -> [bool; 2] {
    [to_a || (to_b && between), to_b || (to_a && between)]
}

/// Height of a corner from the cells meeting there, in z units: the mean of
/// those present. A cell can be absent at the edge of the loaded tiles;
/// physics and the tile outlines then take the mean of the rest, while the
/// mesh builds only with every cell present. None when none is present.
pub fn corner_z(cells: [Option<Ground>; 3]) -> Option<f32> {
    let base = cells.iter().flatten().next()?.z;
    let (sum, n) = cells.iter().flatten().fold((0.0, 0u32), |(s, n), g| (s + g.above(base), n + 1));
    Some(base as f32 + sum / n as f32)
}

/// The six corner heights of a tile, in z units, from a ground lookup over
/// the tiles ([`own_corner_z`]). A corner with no present tile (the owner
/// is absent too) is None.
pub fn cell_corner_zs<G: Into<Ground>>(
    cell: (i32, i32),
    mut ground: impl FnMut(i32, i32) -> Option<G>,
) -> [Option<f32>; 6] {
    let mut ground = |q: i32, r: i32| ground(q, r).map(Into::into);
    let own = ground(cell.0, cell.1);
    std::array::from_fn(|i| {
        let [a, b] = CORNER_NEIGHBOURS[i];
        let tiles = [own, ground(cell.0 + a.0, cell.1 + a.1), ground(cell.0 + b.0, cell.1 + b.1)];
        own_corner_z(tiles, tile_walks(tiles))
    })
}

/// The fan triangle under `p` and its weights, for a cell of `outline`:
/// the corners `(i, j)` it spans and the weights `(centre, i, j)` that
/// place `p` in it. Any per-vertex quantity — height, normal —
/// interpolates across the fan by these weights, as the rasterizer
/// interpolates the drawn triangle. `p` is assumed inside the cell; a
/// point exactly on an edge weighs the same from either side because the
/// edge is shared.
pub fn fan_weights(p: Vec2, outline: &Outline) -> ((usize, usize), Vec3) {
    let d = p - outline.middle;
    if d.length_squared() < 1e-12 {
        return ((0, 1), Vec3::X);
    }
    let i = sector(&outline.corners, d);
    let j = (i + 1) % 6;
    let (a, b) = (outline.corners[i], outline.corners[j]);
    // d = u·a + v·b.
    let det = a.perp_dot(b);
    let (u, v) = (d.perp_dot(b) / det, a.perp_dot(d) / det);
    ((i, j), Vec3::new(1.0 - u - v, u, v))
}

/// How far rock shuts the sky out at a corner of a floor under it, by
/// whether rock is over the floor's height in each of the two tiles beside
/// it there too, a roof or rock whole: by as many of the three as it is
/// over, so the light reaches a tile in at a mouth. At a floor's middle the
/// sky is shut out whole.
pub fn shut_at(over: [bool; 2]) -> f32 {
    (1 + over.into_iter().filter(|&over| over).count()) as f32 / 3.0
}

/// Height (world Y) of the fan surface under `p`, for a cell of `outline`
/// with the given centre height and corner heights.
pub fn fan_height(p: Vec2, outline: &Outline, centre_y: f32, corner_y: [f32; 6]) -> f32 {
    let ((i, j), w) = fan_weights(p, outline);
    w.x * centre_y + w.y * corner_y[i] + w.z * corner_y[j]
}

/// How steep the steepest triangle of a fan is, a height to a distance, for
/// a cell of `outline` with the given centre height and corner heights.
pub fn fan_steepness(outline: &Outline, centre_y: f32, corner_y: [f32; 6]) -> f32 {
    (0..6)
        .map(|i| {
            let j = (i + 1) % 6;
            let (a, b) = (outline.corners[i], outline.corners[j]);
            (b * (corner_y[i] - centre_y) - a * (corner_y[j] - centre_y)).length() / a.perp_dot(b)
        })
        .fold(0.0, f32::max)
}

/// The tile surface's heights (world Y) at the centre and the six corners
/// of the tile at `(q, r)` whose ground is `floor`: the fan
/// [`fan_height`] reads. Neighbours' ground comes from `ground(q, r)`; an
/// absent neighbour leaves its corners to the cells that are present. The
/// mesh is built only once all are, and is then this surface.
pub fn surface_fan<G: Into<Ground>>((q, r): (i32, i32), floor: Ground, ground: impl FnMut(i32, i32) -> Option<G>) -> (f32, [f32; 6]) {
    let centre = floor.above(0);
    (height_y(centre), cell_corner_zs((q, r), ground).map(|z| height_y(z.unwrap_or(centre))))
}

/// Normal of the surface at a corner: that of the plane through the three
/// cell centres around it, as high as the ground runs that meets at the
/// corner. Falls back to up when a cell is absent.
pub fn corner_normal(centres: [Option<Vec3>; 3]) -> Vec3 {
    let [Some(a), Some(b), Some(c)] = centres else { return Vec3::Y };
    let n = (b - a).cross(c - a);
    if n.length_squared() < 1e-12 {
        return Vec3::Y;
    }
    let n = n.normalize();
    if n.y < 0.0 { -n } else { n }
}

/// Normal of the surface at a corner, from the first of the three cells
/// that meet there: `walks` are those among them ([`tile_walks`]) and `y`
/// is the height that cell's own ground meets the corner at. Across a cliff
/// the ground is taken to run on as it is at the corner: what lies past the
/// cliff tilts nothing on this side of it. Cells that share the corner's
/// ground find the one normal, whichever is the first.
pub fn own_corner_normal([own, a, b]: [Vec3; 3], walks: [bool; 3], y: f32) -> Vec3 {
    let [with_a, with_b] = joined(walks);
    let beside = |centre: Vec3, with: bool| Some(if with { centre } else { centre.with_y(y) });
    corner_normal([Some(own), beside(a, with_a), beside(b, with_b)])
}

/// Normal of the surface at a cell centre: the area-weighted mean of its six
/// fan triangles.
pub fn centre_normal(centre: Vec3, corners: [Vec3; 6]) -> Vec3 {
    let mut sum = Vec3::ZERO;
    for i in 0..6 {
        let j = (i + 1) % 6;
        sum += (corners[j] - centre).cross(corners[i] - centre);
    }
    if sum.length_squared() < 1e-12 {
        return Vec3::Y;
    }
    let n = sum.normalize();
    if n.y < 0.0 { -n } else { n }
}

/// The rock at a corner: for each of the three columns about it in turn,
/// the heights it is rock between there, in world Y, as its ground and what
/// is hollow under that meet the corner, and the way the face between it
/// and the next looks there, out of it; none where no face is drawn between
/// the two.
pub struct Rock {
    pub spans: [Vec<(f32, f32)>; 3],
    pub faces: [Option<Vec2>; 3],
}

impl Rock {
    /// The way the rock looks there at the height `y`, out into the air:
    /// midway between the two faces that meet there, so one lights on into
    /// the next as the rock turns, whatever tile's either is. None where all
    /// three columns are rock, or air.
    fn looks(&self, y: f32) -> Option<Vec2> {
        let solid: [bool; 3] = std::array::from_fn(|k| self.spans[k].iter().any(|&(from, to)| from < y && y < to));
        // The one of the three that is not as the others are has both faces.
        let of = (0..3).find(|&k| solid[k] != solid[(k + 1) % 3] && solid[k] != solid[(k + 2) % 3])?;
        let out = [self.faces[of], self.faces[(of + 2) % 3].map(|out| -out)].into_iter().flatten().sum::<Vec2>().try_normalize()?;
        Some(if solid[of] { out } else { -out })
    }
}

/// A band of a face: the shares of the way up from the face's foot to its
/// top that it lies between, and the way it looks at the face's two ends,
/// square to the face where that is not said.
pub struct Band {
    pub from: f32,
    pub to: f32,
    pub looks: [Option<Vec2>; 2],
}

/// A face between two corners, each the rock there and the heights of the
/// face's foot and its top at it, parted where the ground or a roof of a
/// column beside it meets either corner: there another face joins it or
/// leaves it, and the way the rock looks changes at once. So two faces
/// that share an edge look one way at every height of it.
pub fn banded(ends: [(&Rock, f32, f32); 2]) -> Vec<Band> {
    // How near a height is to an end of the face, or to the last, to part
    // nothing.
    const THIN: f32 = 0.02;
    let mut parts = vec![0.0, 1.0];
    for (rock, foot, top) in ends {
        let heights = rock.spans.iter().flatten().flat_map(|&(from, to)| [from, to]);
        parts.extend(heights.filter(|&y| y > foot + THIN && y < top - THIN).map(|y| (y - foot) / (top - foot)));
    }
    parts.sort_by(f32::total_cmp);
    parts.dedup_by(|b, a| *b - *a < 1e-3);
    let band = |pair: &[f32]| {
        let middle = (pair[0] + pair[1]) / 2.0;
        Band { from: pair[0], to: pair[1], looks: ends.map(|(rock, foot, top)| if top - foot > THIN { rock.looks(foot + (top - foot) * middle) } else { None }) }
    };
    parts.windows(2).map(band).collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use bevy::math::Vec3Swizzles;

    /// Holds that of the `faces` of a mesh, six indices to each from its
    /// top's first end round, those that share an upright edge look one way
    /// at every height of it, and gives how many stretches of edges met. The
    /// two sides of a sliver thinned to no width, back to back, share none.
    pub(crate) fn faces_look_one_way<'a>(faces: impl Iterator<Item = &'a [u32]>, positions: &[[f32; 3]], normals: &[[f32; 3]]) -> usize {
        // Each face's two upright edges, by where they stand: the heights
        // each runs between, the way it looks there and the way it faces.
        let mut edges: std::collections::HashMap<(i64, i64), Vec<(f32, f32, Vec3, Vec3)>> = Default::default();
        for face in faces {
            let at = |k: usize| (Vec3::from_array(positions[face[0] as usize + k]), Vec3::from_array(normals[face[0] as usize + k]));
            let faces = (at(1).0 - at(0).0).with_y(0.0).cross(Vec3::NEG_Y).normalize_or_zero();
            for (top, foot) in [(0, 3), (1, 2)] {
                let ((high, looks), (low, looked)) = (at(top), at(foot));
                assert!(looks.distance(looked) < 1e-4, "a band turns between its top and its foot");
                edges.entry(((high.x as f64 * 100.0).round() as i64, (high.z as f64 * 100.0).round() as i64)).or_default().push((low.y, high.y, looks, faces));
            }
        }
        let mut met = 0;
        for (place, edges) in &edges {
            for (i, a) in edges.iter().enumerate() {
                for b in edges[..i].iter().filter(|b| a.1.min(b.1) - a.0.max(b.0) > 0.05 && a.3.dot(b.3) > -0.98) {
                    met += 1;
                    assert!(a.2.distance(b.2) < 1e-3, "at {place:?} one face looks {a:?} and one {b:?}");
                }
            }
        }
        met
    }

    /// A fan rises between any two points of it by no more than its
    /// steepness has it, and by all of that somewhere.
    #[test]
    fn a_fan_is_nowhere_steeper_than_its_steepness() {
        let corners = [0.3, 1.1, -0.4, 0.9, 0.0, -1.2];
        for outline in [HEXAGON, Outline::new(Vec2::ZERO, bent())] {
            let steepness = fan_steepness(&outline, 0.2, corners);
            let at = |p: Vec2| fan_height(p, &outline, 0.2, corners);
            let mut steepest = 0f32;
            for n in 0..3600 {
                let way = Vec2::from_angle(n as f32 * 0.1_f32.to_radians());
                for out in [0.1, 0.25, 0.4] {
                    for step in 0..72 {
                        let along = Vec2::from_angle(step as f32 * 5_f32.to_radians()) * 0.01;
                        steepest = steepest.max((at(way * out + along) - at(way * out)).abs() / 0.01);
                    }
                }
            }
            assert!(steepest <= steepness + 1e-2 && steepest >= steepness * 0.99, "{steepest} against {steepness}");
        }
    }

    const HEXAGON: Outline = Outline {
        middle: Vec2::ZERO,
        corners: [Vec2::new(0.5, -0.866_025_4), Vec2::new(1.0, 0.0), Vec2::new(0.5, 0.866_025_4), Vec2::new(-0.5, 0.866_025_4), Vec2::new(-1.0, 0.0), Vec2::new(-0.5, -0.866_025_4)],
    };

    /// Corners slid every way a corner is.
    fn bent() -> common::corner::Bends {
        use common::corner::Bend;
        common::corner::Bends([Bend::slid(0, 31), Bend::slid(0, -31), Bend::slid(1, 20), Bend::slid(2, 31), Bend::slid(1, -31), Bend::slid(0, 9)])
    }

    fn surface_y<G: Into<Ground>>(at: Vec2, cell: (i32, i32), floor: Ground, floor_centre: Vec3, ground: impl FnMut(i32, i32) -> Option<G>) -> f32 {
        let (centre, corners) = surface_fan(cell, floor, ground);
        fan_height(at, &Outline { middle: floor_centre.xz(), ..HEXAGON }, centre, corners)
    }

    fn flat_at(z: i32) -> impl FnMut(i32, i32) -> Option<i32> {
        move |_, _| Some(z)
    }

    #[test]
    fn corner_is_mean_of_present_cells() {
        let at = |z: i32| Some(Ground::level(z));
        assert_eq!(corner_z([at(0), at(0), at(3)]), Some(1.0));
        assert_eq!(corner_z([at(2), None, at(4)]), Some(3.0));
        assert_eq!(corner_z([None, None, None]), None);
    }

    #[test]
    fn corner_neighbours_are_mutually_adjacent() {
        // The two neighbours sharing a corner must also neighbour each other,
        // or the corner is not a point three cells meet at.
        for [a, b] in CORNER_NEIGHBOURS {
            assert_eq!(qrz::hex_distance(a, b), 1, "{a:?} and {b:?} are not adjacent");
        }
    }

    #[test]
    fn corner_positions_match_between_sharing_cells() {
        // Each corner of cell (0,0) coincides with a corner of both cells
        // that share it, at the same world position.
        let centre = |q: i32, r: i32| {
            let (x, z) = crate::geometry::flat_top_tile_center(q, r, 1.0);
            Vec2::new(x, z)
        };
        let offsets = HEXAGON.corners;
        for (i, [a, b]) in CORNER_NEIGHBOURS.iter().enumerate() {
            let p = centre(0, 0) + offsets[i];
            for n in [a, b] {
                let c = centre(n.0, n.1);
                let hit = offsets.iter().any(|o| (c + *o - p).length() < 1e-4);
                assert!(hit, "corner {i} of (0,0) is not a corner of {n:?}");
            }
        }
    }

    #[test]
    fn flat_ground_is_flat_everywhere() {
        let corners = [height_y(5.0); 6];
        for (x, z) in [(0.0, 0.0), (0.5, 0.3), (-0.9, 0.0), (0.2, -0.8)] {
            let y = fan_height(Vec2::new(x, z), &HEXAGON, height_y(5.0), corners);
            assert!((y - height_y(5.0)).abs() < 1e-5);
        }
    }

    #[test]
    fn fan_weights_are_barycentric_and_pick_the_sector_under_the_point() {
        let offsets = HEXAGON.corners;
        for (i, o) in offsets.iter().enumerate() {
            let j = (i + 1) % 6;
            // A point a third of the way to each of corner i, corner j and
            // the centre lies in sector (i, j) with equal weights.
            let p = (*o + offsets[j]) / 3.0;
            let ((si, sj), w) = fan_weights(p, &HEXAGON);
            assert_eq!((si, sj), (i, j));
            assert!((w.x + w.y + w.z - 1.0).abs() < 1e-5);
            assert!((w - Vec3::splat(1.0 / 3.0)).length() < 1e-5, "sector {i}: {w:?}");
        }
        assert_eq!(fan_weights(Vec2::ZERO, &HEXAGON).1, Vec3::X);
    }

    #[test]
    fn height_at_centre_is_the_cell_height() {
        let corners = [0.0, 1.0, 2.0, 3.0, 4.0, 5.0];
        let y = fan_height(Vec2::ZERO, &HEXAGON, 7.0, corners);
        assert_eq!(y, 7.0);
    }

    #[test]
    fn height_at_a_corner_is_that_corner() {
        let corners = [0.0, 1.0, 2.0, 3.0, 4.0, 5.0];
        for (i, o) in HEXAGON.corners.iter().enumerate() {
            let y = fan_height(*o * 0.9999, &HEXAGON, 7.0, corners);
            assert!((y - corners[i]).abs() < 1e-2, "corner {i}: {y} vs {}", corners[i]);
        }
    }

    #[test]
    fn edge_midpoint_agrees_from_both_sides() {
        // A step: tile (1,0) one higher than everything else. Both tiles
        // sharing the edge between (0,0) and (1,0) must place its midpoint
        // at the same height, from their own fans.
        let height = |q: i32, r: i32| Some(if (q, r) == (1, 0) { 1 } else { 0 });
        let centre = |q: i32, r: i32| {
            let (x, z) = crate::geometry::flat_top_tile_center(q, r, 1.0);
            Vec3::new(x, 0.0, z)
        };
        let mid = (centre(0, 0) + centre(1, 0)) * 0.5;
        let from_a = surface_y(mid.xz(), (0, 0), Ground::level(0), centre(0, 0), height);
        let from_b = surface_y(mid.xz(), (1, 0), Ground::level(1), centre(1, 0), height);
        assert!((from_a - from_b).abs() < 1e-4, "{from_a} vs {from_b}");
        // And it lies strictly between the two tile heights.
        assert!(from_a > height_y(0.0) && from_a < height_y(1.0));
    }

    #[test]
    fn surface_rises_monotonically_toward_a_higher_neighbour() {
        let height = |q: i32, r: i32| Some(if (q, r) == (1, 0) { 3 } else { 0 });
        let (cx, cz) = crate::geometry::flat_top_tile_center(0, 0, 1.0);
        let (nx, nz) = crate::geometry::flat_top_tile_center(1, 0, 1.0);
        let dir = Vec2::new(nx - cx, nz - cz).normalize();
        let mut last = f32::MIN;
        for k in 0..=8 {
            let p = Vec2::new(cx, cz) + dir * (0.1 * k as f32);
            let y = surface_y(p, (0, 0), Ground::level(0), Vec3::new(cx, 0.0, cz), height);
            assert!(y >= last - 1e-6, "dipped at step {k}: {y} < {last}");
            last = y;
        }
    }

    #[test]
    fn absent_neighbours_do_not_move_the_centre() {
        let height = |q: i32, r: i32| ((q, r) == (0, 0)).then_some(4);
        let y = surface_y(Vec2::ZERO, (0, 0), Ground::level(4), Vec3::ZERO, height);
        assert_eq!(y, height_y(4.0));
        assert_eq!(cell_corner_zs((0, 0), flat_at(4)), [Some(4.0); 6]);
    }

    /// Ground lying in a plane is drawn as that plane, across tiles and
    /// inside them, though its levels step: the surface under any point is
    /// the plane's height there.
    #[test]
    fn ground_in_a_plane_is_drawn_as_the_plane() {
        let centre = |q: i32, r: i32| {
            let (x, z) = crate::geometry::flat_top_tile_center(q, r, 1.0);
            Vec3::new(x, 0.0, z)
        };
        // Under one level a tile either way, so every tile meets its neighbours.
        let plane = |p: Vec3| 40.0 + 0.21 * p.x as f64 - 0.13 * p.z as f64;
        let ground = |q: i32, r: i32| Some(Ground::through(plane(centre(q, r))));
        for (q, r) in [(0, 0), (3, -1), (-2, 5)] {
            for off in [Vec2::ZERO, Vec2::new(0.4, 0.2), Vec2::new(-0.7, 0.1), Vec2::new(0.1, -0.8)] {
                let at = centre(q, r) + Vec3::new(off.x, 0.0, off.y);
                let y = surface_y(at.xz(), (q, r), ground(q, r).unwrap(), centre(q, r), ground);
                let want = height_y(plane(at) as f32);
                assert!((y - want).abs() < 2.0 * RISE / Ground::FINE as f32, "({q}, {r}) + {off}: {y} for {want}");
            }
        }
    }

    /// A cliff is a vertical face: between tiles no walk joins, each keeps
    /// its own height at the corners they share, whatever their ground
    /// runs through, so the edge between them stands straight up.
    #[test]
    fn a_cliff_is_a_vertical_face() {
        let (low, high) = (Ground { z: 10, fine: 40 }, Ground { z: 14, fine: -30 });
        let ground = move |q: i32, _: i32| Some(if q >= 1 { high } else { low });
        let (foot, top) = (cell_corner_zs((0, 0), ground), cell_corner_zs((1, 0), ground));
        // The edge between (0, 0) and (1, 0) runs from the low tile's E
        // corner to its SE, which are the high tile's NW and W.
        for (below, above) in [(foot[1], top[5]), (foot[2], top[4])] {
            assert_eq!(below, Some(low.above(0)), "the foot stands at the low ground");
            assert_eq!(above, Some(high.above(0)), "the top stands at the high ground");
        }
    }

    /// A wall stands between tiles two levels apart whatever their ground
    /// runs through, and none between tiles one apart.
    #[test]
    fn a_wall_stands_where_the_levels_are_out_of_reach() {
        let wall = |low: Ground, high: Ground| {
            let ground = move |q: i32, _: i32| Some(if q >= 1 { high } else { low });
            // The corner south of the edge between them: the low tile's SE, the high one's W.
            let (a, b) = (cell_corner_zs((0, 0), ground)[2].unwrap(), cell_corner_zs((1, 0), ground)[4].unwrap());
            (a - b).abs()
        };
        assert!(wall(Ground { z: 10, fine: 127 }, Ground { z: 12, fine: -128 }) > 0.9, "a wall, though the heights are barely a level apart");
        assert!(wall(Ground { z: 10, fine: -128 }, Ground { z: 11, fine: 127 }) < 1e-5, "no wall, though the heights are nearly two apart");
    }

    #[test]
    fn normals_point_up_on_flat_ground() {
        let centre = Vec3::new(0.0, 1.0, 0.0);
        let corners = HEXAGON.corners.map(|o| Vec3::new(o.x, 1.0, o.y));
        assert!((centre_normal(centre, corners) - Vec3::Y).length() < 1e-6);
        let c = [Some(Vec3::ZERO), Some(Vec3::X), Some(Vec3::Z)];
        assert!((corner_normal(c) - Vec3::Y).length() < 1e-6);
    }
}
