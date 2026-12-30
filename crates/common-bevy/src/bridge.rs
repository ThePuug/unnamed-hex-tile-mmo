//! A bridge as it is told of, built and drawn: where it goes, how much of it is built, and what is
//! next. The world says where one may stand ([`world::bridge`]); this is the one rule
//! for building it, which the server applies and the client offers it by.
//!
//! It is built in one order. A tower stands on each shore, raised there; once both do its cables
//! hang between them; and from then its spans are laid, one after another from either end.

use bevy::math::{DVec2, Vec2};
pub use common::building::Piece;
use common::grid::{Ground, HEX_RADIUS};
use serde::{Deserialize, Serialize};
use world::bridge::Crossing;

/// How much of a bridge is built.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Built {
    /// The towers that stand, a bit each from the first end's.
    pub towers: u8,
    /// The spans laid, a bit each from the first end's.
    pub spans: u32,
}

impl Built {
    pub fn with(self, piece: Piece) -> Built {
        match piece {
            Piece::Tower(end) => Built { towers: self.towers | 1 << end, ..self },
            Piece::Span(k) => Built { spans: self.spans | 1 << k, ..self },
        }
    }

    pub fn begun(self) -> bool {
        self != Built::default()
    }

    /// Whether the tower at `end` stands.
    pub fn stands(self, end: usize) -> bool {
        self.towers >> end & 1 == 1
    }

    /// Whether both towers stand, and its cables hang between them.
    pub fn hung(self) -> bool {
        self.stands(0) && self.stands(1)
    }
}

/// How far from the edge a span is laid from, or the end a tower is raised at, one may stand, and how far to either side of the
/// bridge's line, in world units: anywhere on the landing it begins at.
const REACH: f32 = 6.0 * TILE;
const ASIDE: f32 = 5.0 * TILE;
/// How far past that edge one may stand, on the tile that runs over it.
const PAST: f32 = TILE;
/// How near a piece one stands to work on it, in world units: beside it.
const BESIDE: f32 = 1.5 * TILE;
/// How squarely one faces along a bridge to lay its next span: within a sixth of a turn.
const ALONG: f32 = 0.5;

/// Where a tower stands in from its end of the bridge and its legs either side of the line, as the
/// model has them, how wide a leg is, and as high as no one goes over it, in world units.
const TOWER_IN: f32 = TILE;
const LEGS_ASIDE: f32 = 3.2;
const LEG_WIDE: f32 = 0.7;
const LEG_HIGH: f32 = 6.0;

/// How far apart two neighbouring tiles' middles are, in world units.
const TILE: f32 = 1.732_050_8 * HEX_RADIUS;

/// A bridge, told about the tile its first end lies on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bridge {
    /// Its two ends along the ground from the middle of that tile, in world units.
    pub ends: [Vec2; 2],
    /// How high its deck lies.
    pub ground: Ground,
    /// How many spans it is laid in.
    pub spans: u8,
    /// The spans with any deck of their own, a bit each from the first end's: the rest lie on land.
    pub over: u32,
    pub built: Built,
    /// Each tile of its deck that stands on what is close under it, from the tile it is told about,
    /// with its span.
    pub cribs: Vec<(i16, i16, u8)>,
}

/// A place of the world's plane, where a tile is a unit, on the plane the world is drawn on, in
/// world units: a twelfth of a turn on from it.
fn drawn((x, y): (f64, f64)) -> DVec2 {
    const HALF: f64 = 0.866_025_403_784_438_6;
    DVec2::new(1.5 * x - HALF * y, HALF * x + 1.5 * y) * f64::from(HEX_RADIUS)
}

impl Bridge {
    /// The tile the bridge over `crossing` is told about.
    pub fn at(crossing: &Crossing) -> qrz::Qrz {
        let (x, y) = crossing.ends[0];
        let (q, r) = world::world_to_hex(x, y);
        qrz::Qrz { q, r, z: crossing.ground().z }
    }

    /// The bridge over `crossing`, none of it built, `decks` the tiles of its deck.
    pub fn over(crossing: &Crossing, decks: &[((i32, i32), world::bridge::Deck)]) -> Bridge {
        let at = Bridge::at(crossing);
        let (x, y) = world::hex_to_world(at.q, at.r);
        Bridge {
            ends: crossing.ends.map(|end| drawn((end.0 - x, end.1 - y)).as_vec2()),
            ground: crossing.ground(),
            spans: crossing.spans(),
            over: decks.iter().fold(0, |over, (_, deck)| over | 1 << deck.span),
            built: Built::default(),
            cribs: decks.iter().filter(|(_, deck)| deck.stands).map(|&((q, r), deck)| ((q - at.q) as i16, (r - at.r) as i16, deck.span)).collect(),
        }
    }

    /// How long it is from end to end, and the way it runs, in world units.
    pub fn runs(&self) -> (f32, Vec2) {
        let way = self.ends[1] - self.ends[0];
        (way.length(), way.normalize_or_zero())
    }

    /// Whether span `k` is there to be walked: laid, or the land's own.
    pub fn stands(&self, k: u8) -> bool {
        (self.built.spans | !self.over) >> k & 1 == 1
    }

    /// Whether every span of it is laid.
    pub fn whole(&self) -> bool {
        self.over & !self.built.spans == 0
    }

    /// The legs of its towers that stand, as circles a walker goes round.
    pub fn legs(&self) -> Vec<(Vec2, f32, f32)> {
        let (_, way) = self.runs();
        let towers = [(self.ends[0], way), (self.ends[1], -way)].into_iter().enumerate().filter(|(end, _)| self.built.stands(*end));
        towers.flat_map(|(_, (end, inward))| [-1.0, 1.0].map(|side| (end + inward * TOWER_IN + inward.perp() * side * LEGS_ASIDE, LEG_WIDE / 2.0, LEG_HIGH))).collect()
    }

    /// Whether `piece` is one to be built now: a tower that does not stand, or once both do the
    /// first span not there from either end.
    pub fn takes(&self, piece: Piece) -> bool {
        match piece {
            Piece::Tower(end) => !self.built.stands(end.into()),
            Piece::Span(k) => {
                let mut missing = (0..self.spans).filter(|&k| !self.stands(k));
                let first = missing.next();
                self.built.hung() && (first == Some(k) || missing.next_back() == Some(k))
            }
        }
    }

    /// The middle of `piece` along the ground from the tile the bridge is told about, and whether
    /// one standing at `from` is beside it: by a tower's legs, or by an edge of a span.
    pub fn beside(&self, piece: Piece, from: Vec2) -> (Vec2, bool) {
        let ((long, way), span) = (self.runs(), self.runs().0 / f32::from(self.spans));
        let (middle, edges, wide) = match piece {
            Piece::Tower(end) => {
                let at = if end == 0 { TOWER_IN } else { long - TOWER_IN };
                (at, [at; 2], LEGS_ASIDE)
            }
            Piece::Span(k) => (span * (f32::from(k) + 0.5), [span * f32::from(k), span * f32::from(k + 1)], TILE * world::bridge::WIDE as f32 / 2.0),
        };
        let off = from - self.ends[0];
        let near = edges.iter().any(|edge| (off.dot(way) - edge).abs() <= BESIDE) && off.perp_dot(way).abs() <= wide + BESIDE;
        (self.ends[0] + way * middle, near)
    }

    /// What one standing at `from`, along the ground from the tile the bridge is told about, and
    /// facing `facing` builds next: until both towers stand, the one at the end they face across
    /// from, where they stand by it; and from then the first span not there on the way they face,
    /// from the end behind them, where they stand by the edge of what is. None where there is none.
    pub fn next(&self, from: Vec2, facing: Vec2) -> Option<Piece> {
        let (long, way) = self.runs();
        let (off, on) = (from - self.ends[0], facing.normalize_or_zero().dot(way));
        if on.abs() < ALONG || off.perp_dot(way).abs() > ASIDE {
            return None;
        }
        let ahead = on > 0.0;
        if !self.built.hung() {
            let end = usize::from(!ahead);
            let by = (from - self.ends[end]).dot(way).abs() <= REACH;
            return (by && !self.built.stands(end)).then_some(Piece::Tower(end as u8));
        }
        let next = (0..self.spans).map(|k| if ahead { k } else { self.spans - 1 - k }).find(|&k| !self.stands(k))?;
        let edge = long / f32::from(self.spans) * f32::from(if ahead { next } else { next + 1 });
        let short = if ahead { edge - off.dot(way) } else { off.dot(way) - edge };
        (-PAST..=REACH).contains(&short).then_some(Piece::Span(next))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bridge of ten spans along the way `way`, land under the first and the last.
    fn bridge(way: Vec2) -> Bridge {
        let from = Vec2::new(0.4, -0.3);
        Bridge { ends: [from, from + way * 10.0 * 3.0 * TILE], ground: 12.into(), spans: 10, over: 0b01_1111_1110, built: Built::default(), cribs: Vec::new() }
    }

    /// Where one stands `k` spans along `bridge`.
    fn at(bridge: &Bridge, k: f32) -> Vec2 {
        bridge.ends[0] + bridge.runs().1 * k * 3.0 * TILE
    }

    /// Nothing of a bridge is laid until a tower stands on either shore, each raised from its own.
    #[test]
    fn a_bridges_towers_are_raised_first_each_from_its_shore() {
        for turn in [0.0f32, 1.1, 2.9, 4.4] {
            let way = Vec2::from_angle(turn);
            let mut bridge = bridge(way);
            assert!(!bridge.built.begun() && bridge.legs().is_empty());
            for (on, facing, builds) in [(0.0, way, Some(Piece::Tower(0))), (-1.2, way, Some(Piece::Tower(0))), (10.0, -way, Some(Piece::Tower(1))), (0.0, -way, None), (10.0, way, None), (5.0, way, None), (5.0, -way, None)] {
                assert_eq!(bridge.next(at(&bridge, on), facing), builds, "{on} spans along");
            }
            bridge.built = bridge.built.with(Piece::Tower(1));
            assert!(bridge.built.begun() && !bridge.built.hung() && bridge.legs().len() == 2);
            assert_eq!(bridge.next(at(&bridge, 10.0), -way), None, "nothing to lay it from with one tower");
            assert_eq!(bridge.next(at(&bridge, 0.0), way), Some(Piece::Tower(0)));
            bridge.built = bridge.built.with(Piece::Tower(0));
            assert!(bridge.built.hung() && bridge.legs().len() == 4);
            assert_eq!(bridge.next(at(&bridge, 0.0), way), Some(Piece::Span(1)));
        }
    }

    /// Once its cables hang a bridge is laid from either end, always the next span from where its
    /// layer stands and faces, until the two meet.
    #[test]
    fn a_bridge_is_laid_from_either_end_until_it_meets() {
        for turn in [0.0f32, 1.1, 2.9, 4.4] {
            let way = Vec2::from_angle(turn);
            let mut built = bridge(way);
            built.built.towers = 0b11;
            assert!(!built.whole());
            assert_eq!(built.next(at(&built, 0.5), way), Some(Piece::Span(1)), "from the first landing");
            assert_eq!(built.next(at(&built, 9.5), -way), Some(Piece::Span(8)), "and from the other");
            assert_eq!(built.next(at(&built, 0.5), -way), None, "facing inland");
            assert_eq!(built.next(at(&built, 0.5), way.perp()), None, "facing along the shore");
            assert_eq!(built.next(at(&built, 0.5) + way.perp() * 6.0 * TILE, way), None, "off the landing");
            for k in 1..=4 {
                assert_eq!(built.next(at(&built, k as f32 - 0.2), way), Some(Piece::Span(k)));
                built.built = built.built.with(Piece::Span(k));
            }
            assert_eq!(built.next(at(&built, 0.5), way), None, "too far back from the edge");
            for k in (5..=8).rev() {
                assert_eq!(built.next(at(&built, k as f32 + 1.2), -way), Some(Piece::Span(k)));
                built.built = built.built.with(Piece::Span(k));
            }
            assert!(built.whole());
            assert!((0..=20).all(|k| built.next(at(&built, k as f32 / 2.0), way).is_none()), "a whole bridge takes no more");
        }
    }

    /// A piece may be placed from across a landing and is worked on from beside it, and only one that
    /// is next from either end is to be had.
    #[test]
    fn a_piece_is_worked_on_from_beside_it() {
        let way = Vec2::from_angle(0.7);
        let mut bridge = bridge(way);
        let beside = |bridge: &Bridge, piece: Piece, k: f32| bridge.beside(piece, at(bridge, k)).1;
        assert!(bridge.takes(Piece::Tower(0)) && bridge.takes(Piece::Tower(1)) && !bridge.takes(Piece::Span(1)));
        assert!(beside(&bridge, Piece::Tower(0), 0.3) && !beside(&bridge, Piece::Tower(0), 1.2) && !beside(&bridge, Piece::Tower(0), -0.8));
        bridge.built.towers = 0b11;
        assert_eq!((0..10).filter(|&k| bridge.takes(Piece::Span(k))).collect::<Vec<_>>(), vec![1, 8]);
        let far = at(&bridge, -0.9);
        assert_eq!(bridge.next(far, way), Some(Piece::Span(1)), "placed from the far side of the landing");
        assert!(!bridge.beside(Piece::Span(1), far).1 && beside(&bridge, Piece::Span(1), 0.8));
        assert!(!bridge.beside(Piece::Span(1), at(&bridge, 0.8) + way.perp() * 6.0 * TILE).1);
        bridge.built.spans = 0b01_1101_1110;
        assert!(bridge.takes(Piece::Span(5)), "the last one is next from both");
        bridge.built.spans = bridge.over;
        assert!((0..10).all(|k| !bridge.takes(Piece::Span(k))));
    }

    /// The world's plane as it is drawn: every tile's middle falls on the tile's own.
    #[test]
    fn a_place_is_drawn_where_its_tile_is() {
        for (q, r) in [(0, 0), (1, 0), (0, 1), (-7, 3), (240, -511)] {
            let (x, z) = crate::geometry::flat_top_tile_center(q, r, 1.0);
            let at = drawn(world::hex_to_world(q, r)).as_vec2();
            assert!((at - Vec2::new(x, z)).length() < 1e-3, "({q}, {r}) at {at:?}");
        }
    }
}
