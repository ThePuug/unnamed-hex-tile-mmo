//! What a body longer than a tile lies on: its `Loc`, where its front is,
//! and the tiles that came over, nearest first. It follows its front as a
//! snake does, so no part of it is ever where that has not been: in no rock,
//! and over no drop it neither took nor was stretched across.
//!
//! It is worked out from the changes of `Loc` alone, which every client that
//! sees the body is told in order, so the server and each of them have it on
//! the same tiles with nothing more sent: it goes on the wire where a client
//! meets the body, and where `Loc` went otherwise than by a step.

use bevy::prelude::*;
use common::grid::{walked, HEX_RADIUS, RISE};
use qrz::Qrz;
use serde::{Deserialize, Serialize};

use crate::{components::{heading::Heading, Loc}, resources::map::Map};

/// How many tiles it keeps past the last it lies on, to back out by.
const KEPT: usize = 8;

/// How far it is from the middle of a tile to the middle of the next.
pub fn spacing() -> f32 {
    3f32.sqrt() * HEX_RADIUS
}

/// Whether a body that ends `length` behind its position lies on more tiles
/// than its own, and so has a [`Behind`]: past the whole of the next. One
/// that ends short of that, by a long tail, goes as any on four legs.
pub fn is_long(length: f32) -> bool {
    length > 1.5 * spacing()
}

/// The tiles behind a body longer than one.
#[derive(Clone, Component, Debug, Deserialize, PartialEq, Serialize)]
pub struct Behind {
    /// Where its front is: its `Loc`, on the floor of that tile, or where it
    /// is stretched over a gap at the level it goes over that at
    front: Loc,
    /// The tiles its front has left, nearest first, and each as that was
    left: Vec<Loc>,
    /// How far behind its position it ends, in world units
    length: f32,
}

impl Behind {
    /// A body that ends `length` behind its position, stood at `at`: laid out
    /// straight behind the way it faces, over the ground there is.
    pub fn laid(at: Loc, heading: Heading, length: f32, map: &Map) -> Self {
        let back = *at + heading.hex_dir() * -1;
        let mut behind = Behind { front: on_floor(at, map), left: Vec::new(), length };
        let row = std::iter::once(back).chain(back.beyond(*at, behind.most() - 1));
        let mut last = behind.front;
        for tile in row {
            last = on_floor(Loc::new(Qrz { z: last.z, ..tile }), map);
            behind.left.push(last);
        }
        behind
    }

    /// The most tiles it keeps: those it would lie on over level ground, and
    /// [`KEPT`] more.
    fn most(&self) -> usize {
        (self.length / spacing()) as usize + KEPT
    }

    /// Has it follow its front to `to`, and returns whether that was a step
    /// anyone told of `to` would have it follow alike. Onto the tile it last
    /// left it backs, and what is behind it goes back with it. A tile whose
    /// corner it only cut, from one beside `to`, it does not lie on, so it
    /// never lies bent sharper than a sixth of a circle from tile to tile.
    /// Carried further than a tile it lies along the way it was carried, the
    /// straight one.
    pub fn follow(&mut self, to: Loc, map: &Map) -> bool {
        let to = on_floor(to, map);
        let steps = self.front.flat_distance(&to);
        if steps == 0 {
            // Down a face to the floor, and up one from that
            self.front = if to.z < self.front.z { to } else { self.front };
            return true;
        }
        if steps == 1 {
            self.left.insert(0, self.front);
            while self.left.get(1).is_some_and(|before| before.flat_distance(&to) <= 1) {
                self.left.remove(0);
            }
            if self.left.first().is_some_and(|last| last.flat_distance(&to) == 0) {
                self.left.remove(0);
            }
        } else {
            // Backward from the one it came to, nearest first
            let way = to.between(*self.front);
            let mut last = to;
            let over: Vec<Loc> = way.into_iter().take(self.most()).map(|(tile, _)| {
                last = on_floor(Loc::new(Qrz { z: last.z, ..tile }), map);
                last
            }).collect();
            self.left.insert(0, self.front);
            self.left.splice(0..0, over);
        }
        self.front = to;
        self.left.truncate(self.most());
        steps <= 1
    }

    /// The tiles it lies on behind its `Loc`, nearest first: each whose
    /// middle it reaches, by the way along it and up or down every face
    /// between two that are no walk apart. It is counted from the middle of
    /// its front's tile, so it changes only as its `Loc` does.
    pub fn lies(&self) -> impl Iterator<Item = Loc> + '_ {
        let mut gone = 0.0;
        let mut last = self.front;
        self.left.iter().copied().take_while(move |tile| {
            let face = if walked(last.z, tile.z) { 0.0 } else { (last.z - tile.z).abs() as f32 * RISE };
            gone += spacing() + face;
            last = *tile;
            gone < self.length
        })
    }

    /// Every tile it keeps, nearest first: those it [`lies`](Self::lies) on
    /// and those past its end it came over before.
    pub fn left(&self) -> &[Loc] {
        &self.left
    }

    /// The tiles its front may back onto, one after another, nearest first,
    /// and the one past them, which it came to the last of them from: as many
    /// as it keeps past its end, each of which its end goes back onto.
    pub fn backs_by(&self) -> &[Loc] {
        let spare = self.left.len() - self.lies().count();
        &self.left[..self.left.len().min(spare + 1)]
    }

    /// The tile its end comes onto as its front backs by one, where it keeps
    /// one.
    pub fn ends_on(&self) -> Option<Loc> {
        self.left.get(self.lies().count()).copied()
    }
}

/// `at` on the floor of its tile, or as it is where that is further under it
/// than its feet round to on a slope, or the map has none.
fn on_floor(at: Loc, map: &Map) -> Loc {
    map.stood(*at).map(|floor| Loc::new(floor + Qrz::Z)).filter(|floor| walked(floor.z, at.z)).unwrap_or(at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::entity_type::{decorator::Decorator, EntityType};

    /// The salamander's, about: nose to tail near seven, its position a
    /// little behind its nose
    const LONG: f32 = 6.0;

    /// Ground 20 tiles about the origin, each tile's level as `lies` says.
    fn ground(lies: impl Fn(i32, i32) -> i32) -> Map {
        let map = Map::new(qrz::Map::new(HEX_RADIUS, RISE));
        for (q, r) in (-20..=20).flat_map(|q| (-20..=20).map(move |r| (q, r))) {
            map.insert(Qrz { q, r, z: lies(q, r) }, EntityType::Decorator(Decorator::default()));
        }
        map
    }

    fn at(map: &Map, q: i32, r: i32) -> Loc {
        Loc::new(map.get_by_qr(q, r).unwrap().0 + Qrz::Z)
    }

    /// One led from the origin over `way`, facing along its first step.
    fn led(map: &Map, way: &[(i32, i32)]) -> Behind {
        let start = at(map, 0, 0);
        let mut behind = Behind::laid(start, Heading::from_hex(Qrz { q: 1, r: 0, z: 0 }), LONG, map);
        for &(q, r) in way {
            assert!(behind.follow(at(map, q, r), map));
        }
        behind
    }

    fn columns(behind: &Behind) -> Vec<(i32, i32)> {
        behind.lies().map(|tile| (tile.q, tile.r)).collect()
    }

    #[test]
    fn only_a_body_longer_than_a_tile_is_long() {
        assert!(is_long(LONG));
        for (stem, _) in common::body::FRAMES {
            assert_eq!(is_long(common::body::frame(stem).unwrap().rear), ["axolotl", "sailback", "salamander"].contains(stem), "{stem}");
        }
    }

    /// Laid out it is straight behind the way it faces, and it goes where its
    /// front has gone, round every turn of that.
    #[test]
    fn it_lies_where_its_front_has_been() {
        let map = ground(|_, _| 0);
        assert_eq!(columns(&led(&map, &[])), [(-1, 0), (-2, 0), (-3, 0)]);
        assert_eq!(columns(&led(&map, &[(1, 0)])), [(0, 0), (-1, 0), (-2, 0)]);
        assert_eq!(columns(&led(&map, &[(1, 0), (1, 1), (0, 2), (-1, 2)])), [(0, 2), (1, 1), (1, 0)]);
    }

    /// Back onto the tile it last left it backs, along the way it came, and
    /// never lies double.
    #[test]
    fn it_backs_along_the_way_it_came() {
        let map = ground(|_, _| 0);
        let way = [(1, 0), (1, 1), (0, 2)];
        assert_eq!(led(&map, &[way[0], way[1], way[2], way[1]]).lies().collect::<Vec<_>>(), led(&map, &way[..2]).lies().collect::<Vec<_>>());
        let back = led(&map, &[way[0], way[1], way[2], way[1], way[0], (0, 0), (-1, 0)]);
        assert_eq!(columns(&back), [(-2, 0), (-3, 0), (-4, 0)]);
    }

    /// Cutting the corner of a tile it lies by the straight way past it, and
    /// however its front is led it is never bent sharper than it turns.
    #[test]
    fn a_corner_cut_is_not_lain_on() {
        let map = ground(|_, _| 0);
        assert_eq!(columns(&led(&map, &[(1, 0), (1, 1), (2, 0)])), [(1, 0), (0, 0), (-1, 0)]);
        assert_eq!(columns(&led(&map, &[(1, 0), (1, 1), (1, 0)])), columns(&led(&map, &[(1, 0)])));
        let mut behind = led(&map, &[]);
        let mut front = at(&map, 0, 0);
        for step in 0..500usize {
            let Qrz { q, r, .. } = *front + qrz::DIRECTIONS[(step * step + step / 5) % 6];
            if q.abs() > 18 || r.abs() > 18 { continue; }
            front = at(&map, q, r);
            behind.follow(front, &map);
            let line: Vec<Loc> = std::iter::once(front).chain(behind.left().iter().copied()).collect();
            assert!(line.windows(2).all(|two| two[0].flat_distance(&two[1]) == 1), "{line:?}");
            assert!(line.windows(3).all(|three| three[0].flat_distance(&three[2]) == 2), "{line:?}");
        }
    }

    /// Up a ledge its length runs up the face too, so it lies on fewer tiles;
    /// up a slope on as many as over level ground.
    #[test]
    fn a_face_takes_of_its_length() {
        let way = [(1, 0), (2, 0), (3, 0), (4, 0), (5, 0)];
        let ledge = ground(|q, _| if q >= 2 { 3 } else { 0 });
        let on: Vec<usize> = (1..=5).map(|n| led(&ledge, &way[..n]).lies().count()).collect();
        assert_eq!(on, [3, 1, 1, 2, 3]);
        let slope = ground(|q, _| q);
        assert!((1..=5).all(|n| led(&slope, &way[..n]).lies().count() == 3));
    }

    /// Carried off, it lies along the straight way it was carried, and says
    /// that no step has it so.
    #[test]
    fn carried_off_it_lies_along_the_way() {
        let map = ground(|_, _| 0);
        let mut behind = led(&map, &[(1, 0)]);
        assert!(!behind.follow(at(&map, 3, 0), &map));
        assert_eq!(columns(&behind), [(2, 0), (1, 0), (0, 0)]);
        assert!(!behind.follow(at(&map, 3, -18), &map));
        assert_eq!(columns(&behind), [(3, -17), (3, -16), (3, -15)]);
        assert!(behind.left().len() <= behind.most());
    }

    /// A client told of each step has it on the tiles the server has, from
    /// wherever it met it.
    #[test]
    fn whoever_is_told_of_its_steps_has_it_the_same() {
        let map = ground(|q, r| (q - r).rem_euclid(5) / 3);
        let mut server = led(&map, &[]);
        let mut client = None;
        let mut front = at(&map, 0, 0);
        for step in 0..200usize {
            let Qrz { q, r, .. } = *front + qrz::DIRECTIONS[(step * step + step / 7) % 6];
            if q.abs() > 18 || r.abs() > 18 { continue; }
            front = at(&map, q, r);
            server.follow(front, &map);
            match &mut client {
                None if step > 20 => client = Some(server.clone()),
                None => {}
                Some(client) => { client.follow(front, &map); }
            }
            assert!(client.as_ref().is_none_or(|client| *client == server), "after {step} steps");
        }
        assert!(client.is_some());
    }
}
