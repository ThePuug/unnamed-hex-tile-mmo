//! Finding a way over the ground a body can take: A* over the map's
//! tiles, a step at a time to a neighbour, by what the body climbs
//! ([`Climb`]): a walker no more than a level up or down and onto nothing
//! full of what stands on it, so a cliff is no step and a way goes round
//! it; a wild creature a ledge, and a blockade, too.
//!
//! A way is tiles, and tiles turn by sixths of a circle, so one walked a
//! tile at a time staggers across open ground. A walker instead heads for
//! the furthest tile of its way it can walk straight to, a corner of the
//! way ([`corners`]) found once with it, and turns only at those.

use std::{cmp::Reverse, collections::BinaryHeap};

use bevy::{math::{Vec2, Vec3, Vec3Swizzles}, platform::collections::HashMap};
use qrz::{Convert, Qrz};

use crate::{
    components::{behind::spacing, entity_type::actor::SETTLER_PACE, heading::Heading},
    resources::map::Map,
    systems::movement::{blockaded, is_full, Climb, Gap, MOVEMENT_SPEED, SERVER_TICK_MS},
};

/// How many tiles of its way a walker looks along for one to walk
/// straight to: far enough to cross open ground without a turn, near
/// enough that a heading, which is one of a few bearings, has not carried
/// it a tile off the line looked along.
pub const LOOK: usize = 8;

/// How far a walker goes from one look at where it is bound to the next: what
/// a settler covers in the server's tick.
const STRIDE: f32 = MOVEMENT_SPEED * SETTLER_PACE * SERVER_TICK_MS as f32;

/// Whether a walker on the floor tile `from`, `off` its centre, walks
/// straight to the floor tile `to`: each tile it crosses on its way is a step
/// from the one before, by the rule of [`find`]. It goes by the bearing nearest
/// the way to that tile's centre and looks again each [`STRIDE`], so it keeps
/// beside the line there and not on it, and beside a cliff that tells.
pub fn straight(map: &Map, from: Qrz, off: Vec2, to: Qrz) -> bool {
    // All in the frame of `from`: its tiles as differences from it
    let end: Vec3 = map.convert(Qrz { q: to.q - from.q, r: to.r - from.r, z: 0 });
    let (mut pos, mut at) = (off, from);
    for _ in 0..=(1.5 * end.xz().distance(off) / STRIDE) as i32 {
        let Some(heading) = Heading::toward(Vec3::new(pos.x, 0.0, pos.y), end) else { return true };
        let (dir, mut left) = (heading.to_world_dir(), STRIDE);
        loop {
            if (at.q, at.r) == (to.q, to.r) {
                return true;
            }
            let outline = map.outline(from, at);
            let (far, side) = outline.exit(pos, dir);
            if far >= left {
                pos += dir * left;
                break;
            }
            let (q, r) = outline.side(side).facing;
            let Some(floor) = map.stood(Qrz { q: at.q + q, r: at.r + r, z: at.z + 1 }) else { return false };
            if !common::grid::walked(floor.z, at.z) || is_full(map, floor) {
                return false;
            }
            (pos, at, left) = (pos + dir * far, floor, left - far);
        }
    }
    false
}

/// The corners of `way`, the tiles stepped onto after the floor tile
/// `from`: each the furthest tile of the way, no more than [`LOOK`] on,
/// that a walker walks straight to from the corner before it, `from`
/// before the first; where it walks straight to none, the next tile. The
/// way's last tile is the last corner. A walker heading for each in turn
/// walks the way and turns only at them.
pub fn corners(map: &Map, from: Qrz, way: &[Qrz]) -> Vec<Qrz> {
    let mut corners = Vec::new();
    let (mut at, mut done) = (from, 0);
    while done < way.len() {
        let reach = (done + LOOK).min(way.len());
        let next = (done + 1..reach).rev().find(|&k| straight(map, at, Vec2::ZERO, way[k])).unwrap_or(done);
        corners.push(way[next]);
        (at, done) = (way[next], next + 1);
    }
    corners
}

/// Has a walker on the floor tile `from`, `off` its centre, that does not walk
/// straight to the next corner of its `way` from where it stands, go by the
/// next tile of the way there: it has strayed off its line, as one does that
/// walks while it still turns, or the ground is so narrow that the line is
/// clear from the tile's centre and not from beside it. A walker comes near a
/// centre and never onto it, so one sent back there to try again goes round it
/// for good.
pub fn rejoin(map: &Map, from: Qrz, off: Vec2, way: &mut Vec<Qrz>) {
    let Some(&corner) = way.first() else { return };
    if straight(map, from, off, corner) {
        return;
    }
    if let Some(&next) = find(map, from, corner, 0).as_deref().and_then(<[Qrz]>::first).filter(|&&next| next != corner) {
        way.insert(0, next);
    }
}

/// The way [`find`] gives, as a walker takes it: its [`corners`], found
/// once with the way.
pub fn walk(map: &Map, from: Qrz, goal: Qrz, near: i32) -> Option<Vec<Qrz>> {
    find(map, from, goal, near).map(|way| corners(map, from, &way))
}

/// The most tiles a search opens before it gives up: a way round a cliff
/// a camp's width off is found well inside it, and a goal walled off
/// costs no more than this.
pub const SEARCH: usize = 4000;

/// The way from the floor tile `from` to the nearest floor tile within
/// `near` tiles of `goal`, as the tiles stepped onto after `from`, in
/// order: empty where `from` is there already. None where the map holds
/// no such way within [`SEARCH`] tiles. With `near` at none the way ends
/// on `goal`; at one it ends beside it, wherever `goal` can be stood on or
/// not. No step of it climbs or drops more than a level or enters a full
/// tile, and the same map gives the same way. Of the ways as short it is
/// one that keeps by the straight line from `from` to `goal`: many tie on
/// steps, and a walker crosses its way in straight lines, so one that
/// strays from the line is walked as bends.
pub fn find(map: &Map, from: Qrz, goal: Qrz, near: i32) -> Option<Vec<Qrz>> {
    let reached = |at: Qrz| at.flat_distance(&goal) <= near && (near == 0 || (at.q, at.r) != (goal.q, goal.r));
    search(map, from, &[], goal, |at, _| reached(at), Climb::WALK, SEARCH)
}

/// Whether a body longer than a tile, whose front came to the tile it is on
/// from the one beside it `came`, goes on to `next`: straight on, or turned a
/// sixth of a circle to either side. Sharper, it would lie double. One no
/// longer than a tile `came` from none, and goes any way.
pub fn goes_on(came: Option<Qrz>, next: Qrz) -> bool {
    came.is_none_or(|came| came.flat_distance(&next) == 2)
}

/// Whether going from the floor tile `from`, `came` to as [`goes_on`] has
/// it, toward `goal`, a step at a time on foot onto whichever tile lies
/// nearer, comes to a tile `reached` holds of: whether nothing in between
/// needs a way found.
pub fn open(map: &Map, from: Qrz, mut came: Option<Qrz>, goal: Qrz, reached: impl Fn(Qrz) -> bool) -> bool {
    let mut at = from;
    loop {
        if reached(at) {
            return true;
        }
        let left = at.flat_distance(&goal);
        let Some(next) = map.steps(at, Climb::WALK).find(|next| next.flat_distance(&goal) < left && goes_on(came, *next)) else { return false };
        (came, at) = (came.map(|_| at), next);
    }
}

/// How many steps a jump, or a drop past a walk, counts for in a search:
/// what it costs over a step on foot, so a way keeps to the ground where
/// that is no further. A leap over a gap counts for one more than the tiles
/// it goes, and a stride over one for more than it takes a body that clings
/// to go down into it, along until it has room to come round, and up
/// ([`Room::strides`]): what it can slink through it does.
const HOP: i32 = 2;

/// How many steps a tile backed onto counts for in a search: a body backs
/// slower than it goes on, and goes the same ground again.
const BACKS: i32 = 3;

/// And how many more the first of them: to back it stops, and to go on again.
const TURNS_BACK: i32 = 4;

/// The tile beside `from` that the straight way to `to` goes over first: `to`
/// itself where that is beside it.
pub fn first_over(from: Qrz, to: Qrz) -> Qrz {
    let far = from.flat_distance(&to).max(1);
    from + Qrz { q: (to.q - from.q) / far, r: (to.r - from.r) / far, z: 0 }
}

/// Whether the tile `at`, kept as one a body came over, is ground it may stand
/// on: one it was stretched over a gap at is not.
pub fn stands_on(map: &Map, at: Qrz) -> bool {
    map.stood(at + Qrz::Z) == Some(at)
}

/// How high the step from the floor tile `from` onto `to` beside it goes, up
/// or down, for a body that clings: nothing on foot, and over a blockade by
/// that too.
fn faces(map: &Map, from: Qrz, to: Qrz) -> i32 {
    let high = |tile: Qrz| tile.z + if blockaded(map, tile) { 2 } else { 0 };
    let up = high(to) - high(from);
    if common::grid::walked(high(from), high(to)) { 0 } else { up }
}

/// How far a body that clings has gone along the ground from the foot of a
/// face it came down, until it is as far as it takes to go up one: twice as
/// far as it is high ([`Gap::Strides`]).
#[derive(Clone, Copy)]
struct Room {
    /// In tiles, how far that is, and how far one it goes down to must run
    turns: i32,
    enters: i32,
}

impl Room {
    fn of(climb: Climb) -> Self {
        let tiles = |far: f32| (far / spacing()).ceil() as i32;
        match climb.gap {
            Gap::Strides { height, .. } => Room { turns: tiles(2.0 * height), enters: tiles(height) },
            _ => Room { turns: 0, enters: 0 },
        }
    }

    /// How many steps a stride over `far` tiles counts for.
    fn strides(self, far: i32) -> i32 {
        far + if self.turns > 0 { 2 * HOP + self.turns } else { 1 }
    }

    /// How many tiles it is from the foot of a face on `to`, stepped onto
    /// from `from`, where on that it was `gone`; nothing where it is past
    /// all it takes. None where the step is one it has no room for.
    fn after(self, map: &Map, gone: i32, from: Qrz, to: Qrz) -> Option<i32> {
        let along = |tiles: i32| if tiles < self.turns { tiles } else { 0 };
        if self.turns == 0 || from.flat_distance(&to) > 1 {
            return Some(0);
        }
        match faces(map, from, to) {
            0 => Some(if gone == 0 { 0 } else { along(gone + 1) }),
            1.. => (gone == 0).then_some(0),
            _ => {
                let way = to - from;
                let shut = (1..self.enters).any(|n| map.stood(Qrz { q: to.q + way.q * n, r: to.r + way.r * n, z: to.z + 1 }).is_none_or(|next| faces(map, to, next) > 0));
                (!shut).then_some(along(1))
            }
        }
    }

    /// The same of one on the first of `came`, that came to it over the rest.
    fn come(self, map: &Map, came: &[Qrz]) -> i32 {
        let foot = came.windows(2).take(self.turns as usize).position(|two| faces(map, two[1], two[0]) != 0);
        foot.filter(|&n| faces(map, came[n + 1], came[n]) < 0).map_or(0, |n| n as i32 + 1).min(self.turns) % self.turns.max(1)
    }
}

/// The tiles a search has opened, each by its place and how it was entered:
/// how many steps it took, and the tile it was stepped from and how that was,
/// or for one it starts from, how many it has backed onto to be there.
type Found = HashMap<(i32, i32, i32, i32), (i32, Result<(Qrz, i32), usize>)>;

fn key(at: Qrz, entered: i32) -> (i32, i32, i32, i32) {
    (at.q, at.r, at.z, entered)
}

/// The two tiles behind a body come to one `found`, nearest first, what it is
/// stretched over among them: those it stepped from, and past where it began
/// those of `line` it stood on already.
fn lies(found: &Found, line: &[Qrz], (mut at, mut how): (Qrz, i32)) -> Vec<Qrz> {
    let mut behind = Vec::with_capacity(2);
    while behind.len() < 2 {
        match found[&key(at, how)].1 {
            Ok((last, entered)) => {
                if at.flat_distance(&last) > 1 {
                    behind.push(first_over(at, last));
                }
                behind.push(last);
                (at, how) = (last, entered);
            }
            Err(backed) => {
                behind.extend_from_slice(&line[backed + 1..]);
                break;
            }
        }
    }
    behind.truncate(2);
    behind
}

/// The way from the floor tile `from`, by what `climb` steps, to the first
/// tile found `reached` holds of, as [`find`] gives one, searched for
/// toward `goal`. None where there is none within `most` tiles opened. A
/// step of it past a tile or more is over a gap ([`Climb::crosses`]).
///
/// A body longer than a tile goes by its turns ([`goes_on`]) from the tiles
/// it `came` over, nearest first (`Behind::backs_by`), and may first back
/// onto any of those but the last: its way then begins with them. Come down a
/// face it goes up none until it has room to ([`Room`]). `reached` is told of
/// one the tiles behind it too, as it would lie there, nearest first: two of
/// them, which say how its hips and its tail lie.
pub fn search(map: &Map, from: Qrz, came: &[Qrz], goal: Qrz, reached: impl Fn(Qrz, &[Qrz]) -> bool, climb: Climb, most: usize) -> Option<Vec<Qrz>> {
    let room = Room::of(climb);
    // A long body come to a tile another way goes on from it another way, and
    // so does one with less room there
    let entered = |back: Option<Qrz>, at: Qrz, gone: i32| gone * 9 + back.filter(|_| !came.is_empty()).map_or(0, |back| (at.q - back.q + 1) * 3 + at.r - back.r + 1);
    // How far a tile lies off the line from `from` to `goal`, as the area
    // the three span: whole numbers, so ties fall the same way everywhere
    let line = ((goal.q - from.q) as i64, (goal.r - from.r) as i64);
    let off = |at: Qrz| ((at.q - from.q) as i64 * line.1 - (at.r - from.r) as i64 * line.0).abs();
    let mut found = Found::default();
    let mut open = BinaryHeap::new();
    let line_of: Vec<Qrz> = std::iter::once(from).chain(came.iter().copied()).collect();
    for backed in (0..came.len().max(1)).filter(|&backed| backed == 0 || stands_on(map, came[backed - 1])) {
        let (at, back) = (line_of[backed], line_of.get(backed + 1).copied());
        let (steps, entered) = (backed as i32 * BACKS + if backed > 0 { TURNS_BACK } else { 0 }, entered(back, at, room.come(map, &line_of[backed..])));
        found.insert(key(at, entered), (steps, Err(backed)));
        open.push(Reverse((steps + at.flat_distance(&goal), off(at), steps, at.q, at.r, at.z, entered)));
    }
    while let Some(Reverse((_, _, steps, q, r, z, how))) = open.pop() {
        let at = Qrz { q, r, z };
        let Some(&(best, stepped)) = found.get(&key(at, how)) else { continue };
        if best < steps {
            continue;
        }
        let behind = if came.is_empty() { Vec::new() } else { lies(&found, &line_of, (at, how)) };
        if reached(at, &behind) {
            let mut way = Vec::new();
            let mut last = (at, how);
            let backed = loop {
                match found[&key(last.0, last.1)].1 {
                    Ok(back) => way.push(std::mem::replace(&mut last, back).0),
                    Err(backed) => break backed,
                }
            };
            way.extend(came[..backed].iter().rev().filter(|&&tile| stands_on(map, tile)));
            way.reverse();
            return Some(way);
        }
        if found.len() >= most {
            continue;
        }
        let back = stepped.map_or_else(|backed| came.get(backed).copied(), |(back, _)| Some(first_over(at, back))).filter(|_| !came.is_empty());
        for next in map.steps(at, climb).chain(climb.crosses(map, at)).filter(|&next| goes_on(back, first_over(at, next))) {
            let Some(gone) = room.after(map, how / 9, at, next) else { continue };
            let steps = steps + match at.flat_distance(&next) {
                1 if common::grid::walked(at.z, next.z) && !is_full(map, next) => 1,
                1 => HOP,
                far => room.strides(far),
            };
            let entered = entered(Some(first_over(next, at)), next, gone);
            if found.get(&key(next, entered)).is_some_and(|&(best, _)| best <= steps) {
                continue;
            }
            found.insert(key(next, entered), (steps, Ok((at, how))));
            open.push(Reverse((steps + next.flat_distance(&goal), off(next), steps, next.q, next.r, next.z, entered)));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{components::entity_type::{decorator::Decorator, EntityType}, systems::bodies::Shut};

    /// Over open ground a way's corners are few, each a straight walk
    /// from the one before and no further than a walker looks, the last
    /// the way's end; a full tile or a cliff on a line makes a corner
    /// before it, and with nothing straight ahead the next tile is one.
    #[test]
    fn a_ways_corners_are_where_a_walker_turns() {
        let from = Qrz { q: 0, r: 0, z: 0 };
        let open = ground(12, |_, _| (0, common::Cover::NONE));
        let goal = Qrz { q: 9, r: -4, z: 0 };
        let way = find(&open, from, goal, 0).expect("open ground");
        let turns = walk(&open, from, goal, 0).unwrap();
        assert_eq!(turns, corners(&open, from, &way));
        assert!(turns.len() <= way.len().div_ceil(LOOK) + 1 && turns.last() == way.last(), "{turns:?} of {way:?}");
        let mut at = from;
        for &corner in &turns {
            assert!(way.contains(&corner) && straight(&open, at, Vec2::ZERO, corner) && at.flat_distance(&corner) <= LOOK as i32);
            at = corner;
        }
        assert!(corners(&open, from, &[]).is_empty());

        // East along a row the line crosses each tile of the row in turn
        let row: Vec<Qrz> = (1..=6).map(|q| Qrz { q, r: 0, z: 0 }).collect();
        assert_eq!(corners(&open, from, &row), vec![row[5]]);
        let full = (0..common::TILE_SLOTS as usize).fold(common::Cover::NONE, |c, k| c.with_boulder(k));
        let filled = ground(12, |q, r| (0, if (q, r) == (3, 0) { full } else { common::Cover::NONE }));
        let cliff = ground(12, |q, r| (if (q, r) == (3, 0) { 5 } else { 0 }, common::Cover::NONE));
        for barred in [filled, cliff] {
            assert_eq!(corners(&barred, from, &row)[..2], [row[1], row[2]], "one before what bars the line, then the next tile");
        }
    }

    /// A walker keeps to its corner while it walks straight there from where
    /// it stands, and else goes by the next tile of the way: never onto one
    /// beside it that is no walk from there, its corner or not.
    #[test]
    fn a_strayed_walker_goes_by_the_next_tile() {
        // A ledge two levels up along r = 0 that slopes down past q = 3
        let map = ground(8, |q, r| (if r > 0 { 0 } else { (5 - q).clamp(0, 2) }, common::Cover::NONE));
        let mut way = vec![floor(&map, -4, 0)];
        rejoin(&map, floor(&map, 0, 0), Vec2::ZERO, &mut way);
        assert_eq!(way, [floor(&map, -4, 0)]);
        let foot = floor(&map, 0, 1);
        let (mut at, mut way) = (floor(&map, 0, 0), vec![foot]);
        for _ in 0..20 {
            rejoin(&map, at, Vec2::ZERO, &mut way);
            let next = way.remove(0);
            assert!(straight(&map, at, Vec2::ZERO, next), "from {at:?} to {next:?}");
            at = next;
            if way.is_empty() { break }
        }
        assert_eq!(at, foot);
    }

    /// Flat ground `radius` tiles round the origin, each tile's height
    /// and cover as `lies` says.
    fn ground(radius: i32, lies: impl Fn(i32, i32) -> (i32, common::Cover)) -> Map {
        let map = Map::new(qrz::Map::new(1.0, 0.8));
        for q in -radius..=radius {
            for r in (-radius).max(-q - radius)..=radius.min(-q + radius) {
                let (z, cover) = lies(q, r);
                map.insert(Qrz { q, r, z }, EntityType::Decorator(Decorator { cover, is_solid: true }));
            }
        }
        map
    }

    fn floor(map: &Map, q: i32, r: i32) -> Qrz {
        map.get_by_qr(q, r).expect("the ground holds it").0
    }

    /// Over open ground a way is as short as the tiles between, each step
    /// to a neighbour, and the same every time.
    #[test]
    fn a_way_over_open_ground_is_the_shortest() {
        let map = ground(8, |_, _| (0, common::Cover::NONE));
        let (from, goal) = (floor(&map, -5, 0), floor(&map, 5, -2));
        let way = find(&map, from, goal, 0).expect("open ground");
        assert_eq!(way.len() as i32, from.flat_distance(&goal));
        assert_eq!(way.last(), Some(&goal));
        let mut at = from;
        for &step in &way {
            assert_eq!(at.flat_distance(&step), 1);
            at = step;
        }
        assert_eq!(find(&map, from, goal, 0), Some(way));
        assert_eq!(find(&map, from, from, 0), Some(Vec::new()));
    }

    /// Over open ground a way keeps by the straight line to its goal,
    /// whichever way that runs, so its corners are walked without a bend.
    #[test]
    fn a_way_over_open_ground_keeps_by_the_line() {
        let map = ground(24, |_, _| (0, common::Cover::NONE));
        let from = floor(&map, 0, 0);
        let at = |tile: Qrz| -> Vec2 { map.convert(Qrz { q: tile.q - from.q, r: tile.r - from.r, z: 0 }).xz() };
        let tile = at(Qrz { q: 1, r: 0, z: 0 }).length();
        for (q, r) in [(12, -6), (-12, 6), (17, -5), (5, 14), (-9, -11), (20, -19), (3, -21), (-16, 2)] {
            let goal = floor(&map, q, r);
            let line = at(goal).normalize();
            let way = find(&map, from, goal, 0).expect("open ground");
            assert_eq!(way.len() as i32, from.flat_distance(&goal));
            for step in &way {
                assert!(at(*step).perp_dot(line).abs() < tile, "{step:?} strays from the line to ({q}, {r}): {way:?}");
            }
            // Each long stretch between corners runs along the line; a
            // short last one may meet the goal from a tile to its side
            let mut last = Vec2::ZERO;
            for corner in walk(&map, from, goal, 0).unwrap() {
                let leg = at(corner) - last;
                assert!(leg.length() < tile * LOOK as f32 / 2.0 || leg.normalize().dot(line) > 0.96, "the walk to ({q}, {r}) bends at {corner:?}");
                last = at(corner);
            }
        }
    }

    /// A cliff across the straight way is gone round: no step climbs it,
    /// and the way is longer for it.
    #[test]
    fn a_way_goes_round_a_cliff() {
        // A wall of high ground on q = 0, open only at its far end
        let cliff = |q: i32, r: i32| q == 0 && r < 6;
        let map = ground(8, |q, r| (if cliff(q, r) { 5 } else { 0 }, common::Cover::NONE));
        let (from, goal) = (floor(&map, -3, 0), floor(&map, 3, 0));
        let way = find(&map, from, goal, 0).expect("round the end");
        assert!(way.len() as i32 > from.flat_distance(&goal));
        assert!(way.iter().all(|step| !cliff(step.q, step.r)), "no step is on the cliff");
        let mut at = from;
        for &step in &way {
            assert!((step.z - at.z).abs() <= 1);
            at = step;
        }
    }

    /// A full tile is not entered, a goal that is one is come beside, and
    /// a goal walled off has no way.
    #[test]
    fn a_way_ends_beside_what_cannot_be_stood_on() {
        let full = (0..common::TILE_SLOTS as usize).fold(common::Cover::NONE, |c, k| c.with_boulder(k));
        let map = ground(6, |q, r| (0, if (q, r) == (2, 0) { full } else { common::Cover::NONE }));
        let (from, goal) = (floor(&map, -2, 0), floor(&map, 2, 0));
        assert_eq!(find(&map, from, goal, 0), None);
        let way = find(&map, from, goal, 1).expect("beside it");
        assert_eq!(way.last().map(|last| last.flat_distance(&goal)), Some(1));
        assert!(way.iter().all(|step| (step.q, step.r) != (2, 0)));

        let ring = |q: i32, r: i32| qrz::hex_distance((q, r), (0, 0)) == 3;
        let walled = ground(6, |q, r| (0, if ring(q, r) { full } else { common::Cover::NONE }));
        assert_eq!(find(&walled, floor(&walled, 5, 0), floor(&walled, 0, 0), 1), None);
    }

    /// One hearth or blockade filling a tile.
    fn built(kind: common::building::Kind, of: common::Material) -> common::Cover {
        common::building::Construct { kind, of }.raised(common::Cover::NONE).expect("an empty tile takes one")
    }

    /// Up a ledge a way goes by what climbs it, and back down by the same;
    /// a ledge past that is gone round, or is no way at all.
    #[test]
    fn a_way_goes_up_what_its_body_climbs_and_no_higher() {
        let from = Qrz { q: 0, r: 0, z: 0 };
        // Ground beyond q = 3 stands `ledge` levels up, all across
        let up = |ledge: i32| ground(8, move |q, _| (if q >= 3 { ledge } else { 0 }, common::Cover::NONE));
        for (climb, most) in [(Climb::WALK, 1), (Climb::JUMP, 2), (Climb::BOUND, 3)] {
            for ledge in 1..=4 {
                let (map, goal) = (up(ledge), Qrz { q: 5, r: 0, z: ledge });
                let there = search(&map, from, &[], goal, |at, _| at == goal, climb, SEARCH);
                let back = search(&map, goal, &[], from, |at, _| at == from, climb, SEARCH);
                assert_eq!((there.is_some(), back.is_some()), (ledge <= most, ledge <= most), "{climb:?} and a ledge of {ledge}");
                assert!(there.is_none_or(|way| way.len() == 5), "straight up it");
            }
        }
    }

    /// Nothing walks through a ring of blockades; a bound goes over it, but
    /// not over one on a rise, and never over anything else built.
    #[test]
    fn only_a_bound_goes_over_a_blockade() {
        let from = Qrz { q: 0, r: 0, z: 0 };
        let ringed = |ring: common::Cover, rise: i32| ground(9, move |q, r| {
            let out = qrz::hex_distance((q, r), (6, 0));
            (if out == 1 { rise } else { 0 }, if out == 1 { ring } else { common::Cover::NONE })
        });
        let goal = Qrz { q: 6, r: 0, z: 0 };
        let way = |map: &Map, climb| search(map, from, &[], goal, |at, _| at == goal, climb, SEARCH);
        let blockade = built(common::building::Kind::Blockade, common::Material::Hardwood);
        let hearth = built(common::building::Kind::Hearth, common::Material::Limestone);
        for climb in [Climb::WALK, Climb::JUMP] {
            assert!(way(&ringed(blockade, 0), climb).is_none(), "{climb:?} goes over no blockade");
        }
        assert_eq!(way(&ringed(blockade, 0), Climb::BOUND).map(|way| way.len()), Some(6), "straight over");
        assert!(way(&ringed(blockade, 1), Climb::BOUND).is_some(), "a level up it is still topped");
        assert!(way(&ringed(blockade, 2), Climb::BOUND).is_none(), "two up it is not");
        assert!(way(&ringed(hearth, 0), Climb::BOUND).is_none(), "a hearth is gone over by nothing");
        let stakes = std::iter::successors(common::building::Fixture::Stakes.begun(common::Cover::NONE), |&raising| common::building::advanced(raising)).last().expect("an empty tile takes them");
        assert!(way(&ringed(stakes, 0), Climb::BOUND).is_none(), "nor are a hub's stakes");
    }

    /// Going straight serves where every step on foot leads nearer, and
    /// not into a wall.
    #[test]
    fn ground_is_open_where_straight_steps_reach() {
        let from = Qrz { q: 0, r: 0, z: 0 };
        let goal = Qrz { q: 6, r: 0, z: 0 };
        let at = |goal: Qrz| move |at: Qrz| (at.q, at.r) == (goal.q, goal.r);
        assert!(open(&ground(8, |_, _| (0, common::Cover::NONE)), from, None, goal, at(goal)));
        assert!(!open(&ground(8, |q, _| (if q == 3 { 2 } else { 0 }, common::Cover::NONE)), from, None, goal, at(goal)));
        assert!(open(&ground(8, |q, _| (q.max(0), common::Cover::NONE)), from, None, Qrz { z: 6, ..goal }, at(goal)), "up a slope");
    }

    /// Whether a body longer than a tile that came to `from` over `came` goes
    /// by `way`: backing onto those first, and turned no sharper than it
    /// turns from there on.
    fn goes_by(from: Qrz, came: &[Qrz], way: &[Qrz]) -> bool {
        let backed = way.iter().zip(came).take_while(|(on, back)| on == back).count();
        let start = if backed == 0 { from } else { came[backed - 1] };
        let line: Vec<Qrz> = [came[backed], start].into_iter().chain(way[backed..].iter().copied()).collect();
        line.windows(3).all(|three| goes_on(Some(three[0]), three[2])) && line.windows(2).all(|two| two[0].flat_distance(&two[1]) == 1)
    }

    /// To a tile behind it a long body comes round, turned no sharper than it
    /// turns, and wherever the tile lies it finds a way; one beside it that a
    /// step ahead would do for it steps to.
    #[test]
    fn a_long_body_comes_round() {
        let map = ground(12, |_, _| (0, common::Cover::NONE));
        let from = Qrz { q: 0, r: 0, z: 0 };
        let came: Vec<Qrz> = (1..=3).map(|k| Qrz { q: -k, r: 0, z: 0 }).collect();
        for goal in (1..=5).flat_map(|radius| from.ring(radius)) {
            let way = search(&map, from, &came[..1], goal, |at, _| at == goal, Climb::WALK, SEARCH).unwrap_or_else(|| panic!("no way to {goal:?}"));
            assert!(way.last() == Some(&goal) && goes_by(from, &came, &way), "{way:?}");
            let ahead = open(&map, from, Some(came[0]), goal, |at| at == goal);
            assert!(!ahead || way.len() as i32 == from.flat_distance(&goal), "{way:?}");
        }
        assert!(!open(&map, from, Some(came[0]), came[1], |at| at == came[1]), "what is behind it is not straight ahead");
    }

    /// At the end of a way a tile wide it backs out, by no more tiles than it
    /// came over, and goes on from the first that lets it; with too few it
    /// has no way.
    #[test]
    fn a_long_body_backs_out_of_a_dead_end() {
        let lane = |q: i32, r: i32| q <= -4 || r == 0 && q <= 0;
        let map = ground(12, move |q, r| (if lane(q, r) { 0 } else { 9 }, common::Cover::NONE));
        let from = Qrz { q: 0, r: 0, z: 0 };
        let came: Vec<Qrz> = (1..=8).map(|k| Qrz { q: -k, r: 0, z: 0 }).collect();
        let goal = Qrz { q: -6, r: 4, z: 0 };
        let way = search(&map, from, &came, goal, |at, _| at == goal, Climb::WALK, SEARCH).expect("a way out");
        assert!(way[..4] == came[..4] && goes_by(from, &came, &way), "{way:?}");
        assert_eq!(search(&map, from, &came[..3], goal, |at, _| at == goal, Climb::WALK, SEARCH), None);
    }

    /// Round a tile a foe's body shuts to it a long body finds a way, and none
    /// where bodies shut every one; and it is told how it would lie at the end.
    #[test]
    fn a_way_goes_round_a_foes_body() {
        let map = ground(12, |_, _| (0, common::Cover::NONE));
        let from = Qrz { q: 0, r: 0, z: 0 };
        let came: Vec<Qrz> = (1..=3).map(|k| Qrz { q: -k, r: 0, z: 0 }).collect();
        let foe = Qrz { q: 1, r: 0, z: 0 };
        let goal = Qrz { q: 3, r: 0, z: 0 };
        let round = |shut: &[Qrz]| {
            let ends = std::cell::RefCell::new(Vec::new());
            let reached = |at: Qrz, behind: &[Qrz]| at == goal && { ends.replace(behind.to_vec()); true };
            let way = search(&map, from, &came[..1], goal, reached, Climb::WALK.round(Shut::of(from, shut.iter().copied())), SEARCH);
            way.inspect(|way| assert_eq!(ends.into_inner(), [way[way.len() - 2], way[way.len() - 3]], "how it lies at the end of {way:?}"))
        };
        assert_eq!(round(&[]).map(|way| way.contains(&foe)), Some(true), "straight through where none stands");
        assert_eq!(round(&[foe]).map(|way| way.contains(&foe)), Some(false));
        assert_eq!(round(&from.ring(1)), None);
    }

    fn slinker() -> Climb {
        Climb::BOUND.by(Some(&common::body::frame("salamander").unwrap()), crate::systems::movement::MOVEMENT_SPEED)
    }

    /// Over a trench `wide` tiles across and `deep` levels down, as long as
    /// the ground is wide, or no longer than a tile between ground a slinker
    /// cannot climb: the way a salamander has, by the levels it goes at, its
    /// front's on each tile it steps onto.
    fn over_a_trench(wide: i32, deep: i32, long: bool) -> Option<Vec<i32>> {
        let map = ground(12, move |q, r| (match (1..=wide).contains(&q) { true if long || r == 0 => -deep, true => 40, false => 0 }, common::Cover::NONE));
        let from = Qrz { q: -2, r: 0, z: 0 };
        let goal = Qrz { q: wide + 3, r: 0, z: 0 };
        let way = search(&map, from, &[Qrz { q: -3, ..from }], goal, |at, _| at == goal, slinker(), 6000)?;
        Some(way.iter().map(|tile| tile.z).collect())
    }

    /// A slinker goes down into a trench and up out of it where that is wide
    /// enough for it to come round in, across it or along it, and no deeper
    /// than it slinks; strides over one it cannot, and has no way over a wide
    /// one it cannot.
    #[test]
    fn a_slinker_slinks_where_it_can_and_strides_where_it_cannot() {
        for long in [false, true] {
            assert_eq!(over_a_trench(2, 2, long), Some(vec![0, 0, -2, -2, 0, 0, 0]));
            assert_eq!(over_a_trench(3, 4, long), Some(vec![0, 0, -4, -4, -4, 0, 0, 0]));
            assert_eq!(over_a_trench(1, 30, long), Some(vec![0, 0, 0, 0, 0]), "a chasm");
            assert_eq!(over_a_trench(2, 30, long), None);
        }
        assert_eq!(over_a_trench(1, 2, false), Some(vec![0, 0, 0, 0, 0]), "too narrow to come round in");
        let along = over_a_trench(1, 2, true).unwrap();
        assert_eq!(along.iter().filter(|&&z| z == -2).count(), 2, "and with room along it that way: {along:?}");
    }

    /// Down in a hole a tile wide it goes up no other side of it, but backs
    /// out by the one it came down; in one of two tiles it may go on up.
    #[test]
    fn out_of_a_narrow_hole_a_slinker_backs() {
        for (wide, backs) in [(1, true), (2, false)] {
            let map = ground(12, move |q, r| (if r == 0 && (1..=wide).contains(&q) { -2 } else { 0 }, common::Cover::NONE));
            let from = Qrz { q: wide, r: 0, z: -2 };
            let came: Vec<Qrz> = (1..=8).map(|n| floor(&map, wide - n, 0)).collect();
            let goal = floor(&map, 5, 0);
            let way = search(&map, from, &came, goal, |at, _| at == goal, slinker(), 6000).unwrap();
            assert_eq!(way[0] == came[0], backs, "{wide} wide: {way:?}");
        }
    }

    /// What leaps goes over a chasm a tile wide and round one of two.
    #[test]
    fn a_way_leaps_a_narrow_chasm() {
        for (wide, leaps) in [(1, true), (2, false)] {
            let map = ground(12, move |q, r| (if (1..=wide).contains(&q) && r < 8 { -30 } else { 0 }, common::Cover::NONE));
            let (from, goal) = (floor(&map, -1, 0), floor(&map, 5, 0));
            let climb = Climb::BOUND.by(None, crate::systems::movement::MOVEMENT_SPEED);
            let way = search(&map, from, &[], goal, |at, _| at == goal, climb, 6000).unwrap();
            assert_eq!(way.len() as i32 == from.flat_distance(&goal) - 1, leaps, "{way:?}");
            assert!(way.iter().all(|tile| tile.z == 0));
        }
    }
}
