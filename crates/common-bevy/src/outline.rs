//! A tile's outline on the ground: where its six corners stand about its
//! middle, at its hexagon's or slid onto the line of a cliff that goes by
//! (`common::corner::Bend`), and which tile a place lies in by them.
//!
//! However it is bent a tile keeps its middle, its six sides, each to the
//! neighbour a hexagon's faces, and its corners in turn round it, so the
//! lines from its middle to its corners part it into six triangles, a
//! side to each. What is asked of an outline is asked of those, for a
//! bent tile may turn in at a corner and a hexagon's own rules, which
//! read each side as a line without end, would bar it from its own
//! ground.

use bevy::math::Vec2;

use common::corner::{Bends, CORNER_NEIGHBOURS};

/// A tile's outline, in the plane its middle is given in.
#[derive(Clone, Copy, Debug)]
pub struct Outline {
    pub middle: Vec2,
    /// Its corners from its middle, in turn from the north-east.
    pub corners: [Vec2; 6],
}

/// A side of an outline, or a line a walk is held at short of one.
#[derive(Clone, Copy, Debug)]
pub struct Side {
    /// Where the tile across it lies from this one.
    pub facing: (i32, i32),
    /// Its first end, counted round the tile, the unit way from there to
    /// the next and how far that is.
    pub from: Vec2,
    pub along: Vec2,
    pub length: f32,
    /// The unit way out of the tile over it.
    pub out: Vec2,
    /// Whether it holds at each end what goes on past that end there.
    ends: [bool; 2],
}

impl Side {
    fn between(facing: (i32, i32), from: Vec2, to: Vec2) -> Self {
        let length = from.distance(to);
        let along = (to - from) / length;
        // Round the tile its inside lies to the left.
        Side { facing, from, along, length, out: Vec2::new(along.y, -along.x), ends: [true; 2] }
    }

    /// How far a place lies inside the side, off the line it is on.
    pub fn off(&self, at: Vec2) -> f32 {
        (self.from - at).dot(self.out)
    }

    /// Whether it holds what goes the way `dir` at a place on it, or past
    /// it by no more than `margin`: what is abreast of it, and at an end
    /// that lets go, only what does not go on past that.
    pub fn holds(&self, at: Vec2, dir: Vec2, margin: f32) -> bool {
        let (goes, comes) = (dir.dot(self.along), (at - self.from).dot(self.along));
        // How far it is to the end `dir` goes toward, and from the other.
        let (left, from, end) = if goes > 0.0 { (self.length - comes, comes, 1) } else { (comes, self.length - comes, 0) };
        from >= -TOLD && left >= if self.ends[end] { -TOLD } else { TOLD } && self.off(at) >= -margin - TOLD
    }

    /// How far along the unit `dir` a walk from `at` comes to it: nothing
    /// from past it by no more than `margin`, and none where it does not
    /// go toward it or it does not hold it there ([`Side::holds`]).
    pub fn met(&self, at: Vec2, dir: Vec2, margin: f32) -> Option<f32> {
        let toward = dir.dot(self.out);
        if toward < 1e-6 {
            return None;
        }
        let far = (self.off(at) / toward).max(0.0);
        self.holds(at + dir * far, dir, margin).then_some(far)
    }

    /// How far a slide along it the way `dir` goes until it lets go: never,
    /// at an end that holds, for the next line there holds it too.
    pub fn left(&self, at: Vec2, dir: Vec2) -> f32 {
        let stands = (at - self.from).dot(self.along);
        let (left, end) = if dir.dot(self.along) > 0.0 { (self.length - stands, 1) } else { (stands, 0) };
        if self.ends[end] { f32::INFINITY } else { left.max(0.0) }
    }
}

/// How finely two places on a line are told apart, in world units.
const TOLD: f32 = 1e-4;

/// Which of the six triangles about a tile's middle `at` lies in, from
/// there: the one whose side runs from the corner of that number.
pub fn sector(corners: &[Vec2; 6], at: Vec2) -> usize {
    (0..6).find(|&i| corners[i].perp_dot(at) >= 0.0 && at.perp_dot(corners[(i + 1) % 6]) > 0.0).unwrap_or(0)
}

impl Outline {
    pub fn new(middle: Vec2, bends: Bends) -> Self {
        Outline { middle, corners: corners(bends) }
    }

    /// The side from corner `i` to the next.
    pub fn side(&self, i: usize) -> Side {
        Side::between(CORNER_NEIGHBOURS[i][0], self.middle + self.corners[i], self.middle + self.corners[(i + 1) % 6])
    }

    pub fn sides(&self) -> [Side; 6] {
        std::array::from_fn(|i| self.side(i))
    }

    /// The lines a walk outside the tile is held at where the tile
    /// refuses it: its outline grown by `margin`, so they lie where they
    /// do whichever tile the walk is in, and a wall that runs on from one
    /// tile beside it to the next holds a walk along one line. Of the side
    /// from corner `i` first, then of the sides either side of that, which
    /// a walk across side `i` may meet round its ends. Each is told as the
    /// walk has it, its way out the way in.
    pub fn grown(&self, i: usize, margin: f32) -> [Side; 3] {
        let out = |k: usize| self.side(k % 6).out;
        let corner = |k: usize| {
            let (a, b) = (out(k + 5), out(k));
            self.middle + self.corners[k % 6] + (a + b) * (margin / (1.0 + a.dot(b)))
        };
        // Where the wall turns in toward the walk, the two lines there hold
        // it between them; round any other corner it goes on past the end.
        let turns_in = |k: usize| out(k + 5).perp_dot(out(k)) < 0.0;
        [i, i + 5, i + 1].map(|k| Side { ends: [turns_in(k + 1), turns_in(k)], ..Side::between((0, 0), corner(k + 1), corner(k)) })
    }

    /// The side the tile at `facing` from this one is across.
    pub fn toward(&self, facing: (i32, i32)) -> Option<Side> {
        (0..6).find(|&i| CORNER_NEIGHBOURS[i][0] == facing).map(|i| self.side(i))
    }

    /// The side a place lies past, none where it lies in the tile.
    fn past(&self, at: Vec2) -> Option<usize> {
        let at = at - self.middle;
        let i = sector(&self.corners, at);
        let (from, to) = (self.corners[i], self.corners[(i + 1) % 6]);
        ((to - from).perp_dot(at - from) < 0.0).then_some(i)
    }

    /// Where the tile across the side a place lies past lies from this
    /// one, none where the place lies in the tile.
    pub fn beyond(&self, at: Vec2) -> Option<(i32, i32)> {
        self.past(at).map(|i| CORNER_NEIGHBOURS[i][0])
    }

    /// Where a walk from `from`, a place in the tile, along the unit
    /// `dir` leaves it: how far on, and over which side. A place a hair
    /// past a side, as rounding leaves it, leaves over it at once, and a
    /// walk of no direction never.
    pub fn exit(&self, from: Vec2, dir: Vec2) -> (f32, usize) {
        let at = from - self.middle;
        let mut i = sector(&self.corners, at);
        let mut gone = 0f32;
        // Triangle by triangle: out over its side, or over one of the
        // lines to the middle into the next.
        for _ in 0..=6 {
            let (a, b) = (self.corners[i], self.corners[(i + 1) % 6]);
            let far = |on: Vec2, out: Vec2| {
                let toward = dir.dot(out);
                if toward > 0.0 { ((on - at).dot(out) / toward).max(gone) } else { f32::INFINITY }
            };
            let side = b - a;
            let (over, back, on) = (far(a, Vec2::new(side.y, -side.x)), far(a, Vec2::new(a.y, -a.x)), far(b, Vec2::new(-b.y, b.x)));
            if over <= back && over <= on {
                return (over, i);
            }
            (gone, i) = if back < on { (back, (i + 5) % 6) } else { (on, (i + 1) % 6) };
        }
        (gone, i)
    }
}

/// A tile's corners from its middle, in turn from the north-east.
pub fn corners(bends: Bends) -> [Vec2; 6] {
    bends.corners().map(Vec2::from)
}

/// Bent ground to try things on.
#[cfg(test)]
pub(crate) mod bent {
    use common::corner::{parted, Bend, Bends, CORNER_NEIGHBOURS};
    use qrz::Qrz;

    use crate::resources::map::Map;

    /// Whole numbers under 97 with no order to them, the same every time.
    pub fn drawn(q: i32, r: i32, salt: i32) -> i32 {
        let mixed = (q as i64).wrapping_mul(73_856_093) ^ (r as i64).wrapping_mul(19_349_663) ^ (salt as i64).wrapping_mul(83_492_791);
        ((mixed ^ (mixed >> 13)).wrapping_mul(1_274_126_177) >> 7).rem_euclid(97) as i32
    }

    /// Bends every corner a cliff goes by within `radius` of `middle`, as
    /// the world's are bent: from the tile the cliff parts from the
    /// others, one place for all three, each as far as `salt` and where it
    /// lies from the middle draw it, many as far as a corner slides.
    pub fn bend(map: &Map, middle: Qrz, radius: i32, salt: i32) {
        let level = |(q, r): (i32, i32)| map.ground_at(middle.q + q, middle.r + r).map(|ground| ground.z);
        for q in -radius..=radius {
            for r in -radius..=radius {
                let bends = std::array::from_fn(|i| {
                    let about = [(0, 0), CORNER_NEIGHBOURS[i][0], CORNER_NEIGHBOURS[i][1]].map(|(dq, dr)| (q + dq, r + dr));
                    let [Some(a), Some(b), Some(c)] = about.map(level) else { return Bend::default() };
                    let Some(of) = parted([a, b, c]) else { return Bend::default() };
                    let (x, y) = about.iter().fold((0, 0), |(x, y), &(q, r)| (x + q, y + r));
                    Bend::slid(of, (drawn(x, y, 100 + salt) - 48).clamp(-Bend::STEPS, Bend::STEPS))
                });
                map.set_bends(middle.q + q, middle.r + r, Bends(bends));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::math::{Vec3, Vec3Swizzles};
    use qrz::{Convert, Qrz};

    use super::bent::{bend, drawn};
    use super::*;
    use crate::components::entity_type::{decorator::Decorator, EntityType};
    use crate::resources::map::Map;

    const R: i32 = 9;

    /// Ground of cliffs and ledges, every corner by one bent.
    fn cliffs() -> Map {
        let map = Map::new(qrz::Map::new(common::grid::HEX_RADIUS, common::grid::RISE));
        for q in -R..=R {
            for r in -R..=R {
                map.insert(Qrz { q, r, z: drawn(q, r, 1) % 7 }, EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false }));
            }
        }
        bend(&map, Qrz { q: 0, r: 0, z: 0 }, R, 3);
        map
    }

    /// Places about the middle of the ground, and ways from them.
    fn places() -> impl Iterator<Item = (Vec2, Vec2)> {
        let share = |n: i32, of: i32| drawn(n, of, 2) as f32 / 97.0 + drawn(of, n, 5) as f32 / (97.0 * 97.0);
        (0..6000).map(move |n| (Vec2::new(share(n, 1) - 0.5, share(n, 2) - 0.5) * 12.0, Vec2::from_angle(share(n, 3) * std::f32::consts::TAU)))
    }

    /// Every place lies in one tile, the same one from whichever tile it
    /// is given, inside that tile's outline and outside every other's.
    #[test]
    fn a_place_lies_in_one_tile_alone() {
        let map = cliffs();
        let middle = Qrz { q: 0, r: 0, z: 0 };
        let mut bent = 0;
        for (at, _) in places() {
            let at = Vec3::new(at.x, 0.0, at.y);
            let tile = map.tile_at(middle, at);
            if map.outline(middle, tile).sides().iter().any(|side| side.off(at.xz()) < 1e-3) {
                continue;
            }
            bent += (tile != map.convert(at)) as u32;
            assert_eq!(map.outline(middle, tile).beyond(at.xz()), None, "{at} lies outside {tile:?}");
            for from in [(1, 0), (-1, 1), (3, -2)].map(|(q, r)| Qrz { q, r, z: 0 }) {
                let away: Vec3 = map.convert(from);
                let there = map.tile_at(from, at - away);
                assert_eq!(there, tile, "{at} from {from:?}");
            }
            for (q, r) in CORNER_NEIGHBOURS.map(|[beside, _]| beside) {
                assert!(map.outline(middle, tile + Qrz { q, r, z: 0 }).beyond(at.xz()).is_some(), "{at} lies in {tile:?} and in the tile ({q}, {r}) from it");
            }
        }
        assert!(bent > 100, "{bent} places lay in another tile than their hexagon's");
    }

    /// A walk leaves a tile over the side it comes to first, onto it, and
    /// into the tile across it; and no walk of no direction leaves.
    #[test]
    fn a_walk_leaves_over_the_side_it_comes_to() {
        let map = cliffs();
        let middle = Qrz { q: 0, r: 0, z: 0 };
        for (at, dir) in places() {
            let tile = map.tile_at(middle, Vec3::new(at.x, 0.0, at.y));
            let outline = map.outline(middle, tile);
            let (far, i) = outline.exit(at, dir);
            let side = outline.side(i);
            assert!(side.off(at + dir * far).abs() < 1e-3, "{at} along {dir} leaves {} off its side", side.off(at + dir * far));
            let along = (at + dir * far - side.from).dot(side.along);
            assert!(along > -1e-3 && along < side.length + 1e-3, "{at} along {dir} leaves past the end of its side");
            for share in [0.2, 0.5, 0.8, 0.98] {
                let on = at + dir * far * share;
                let out = outline.past(on).map_or(0.0, |i| -outline.side(i).off(on));
                assert!(out < 1e-3, "{at} along {dir} is {out} out of its tile before it leaves");
            }
            assert_eq!(outline.exit(at, Vec2::ZERO).0, f32::INFINITY);
        }
    }

    /// A tile's grown outline stands its margin off each of its sides, and
    /// the lines beside each other meet in a point.
    #[test]
    fn a_grown_outline_stands_its_margin_off() {
        let map = cliffs();
        for q in -5..5 {
            for r in -5..5 {
                let outline = map.outline(Qrz { q, r, z: 0 }, Qrz { q, r, z: 0 });
                for i in 0..6 {
                    let [line, before, after] = outline.grown(i, 0.01);
                    let side = outline.side(i);
                    for end in [line.from, line.from + line.along * line.length] {
                        assert!((side.off(end) + 0.01).abs() < 1e-5, "side {i} of ({q}, {r}) held {} off", -side.off(end));
                    }
                    assert!(line.from.distance(after.from + after.along * after.length) < 1e-5 && before.from.distance(line.from + line.along * line.length) < 1e-5, "the lines of side {i} of ({q}, {r}) part");
                }
            }
        }
    }
}
