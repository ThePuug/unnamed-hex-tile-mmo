//! Where a bridge may stand, and where its deck lies.
//!
//! **A bridge has one place.** Two islands of a continent whose coasts come near each other have
//! a landing each for it, at one height ([`Crossing`]), and its deck runs level and straight from
//! the middle of the one to the middle of the other, [`WIDE`] tiles across. Where the land has
//! ground at its height the deck is that ground, and where it has none the deck is a tile of its
//! own over whatever lies there ([`World::deck`]).
//!
//! It is laid a **span** at a time, each as near [`SPAN`] tiles long as a whole number of them
//! goes into it. Which spans are laid is not the world's to say: a bridge is what players built.

use common::exact::Exact;
use common::grid::{walked, Ground, HEADROOM};

use crate::world::through;
use crate::{hex_to_world, world_to_hex, CellId, World};

/// How wide a deck is, and about how long a span of it, in tiles.
pub const WIDE: f64 = 3.0;
pub const SPAN: f64 = 3.0;

/// Where a bridge may stand between two islands: their cells, the middle of the landing each has
/// for it, in tiles on the world's plane, and how high both stand, in levels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crossing {
    pub of: [CellId; 2],
    pub ends: [(f64, f64); 2],
    pub height: f64,
}

/// A tile of a deck, whether or not its span is laid: which bridge and which span it is of, how
/// high it lies, and whether it stands on what is under it, which is nearer than anything goes
/// under it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Deck {
    pub of: [CellId; 2],
    pub span: u8,
    pub ground: Ground,
    pub stands: bool,
}

impl Crossing {
    /// How long it is from the one end to the other, in tiles.
    pub fn long(&self) -> f64 {
        let [a, b] = self.ends;
        (b.0 - a.0).span(b.1 - a.1)
    }

    /// How many spans it is laid in.
    pub fn spans(&self) -> u8 {
        (self.long() / SPAN).round().max(1.0) as u8
    }

    /// The height of its deck as a tile has it.
    pub fn ground(&self) -> Ground {
        through(self.height.round() as i32, self.height)
    }

    /// How far along it from its first end a place lies, and how far to its left, in tiles.
    pub fn along(&self, at: (f64, f64)) -> (f64, f64) {
        let ([a, b], long) = (self.ends, self.long());
        let ((ux, uy), (x, y)) = (((b.0 - a.0) / long, (b.1 - a.1) / long), (at.0 - a.0, at.1 - a.1));
        (x * ux + y * uy, x * uy - y * ux)
    }

    /// The span a place lies on: none off the deck.
    pub fn span_at(&self, at: (f64, f64)) -> Option<u8> {
        let ((on, off), long, spans) = (self.along(at), self.long(), self.spans());
        (off.abs() <= WIDE / 2.0 && (0.0..=long).contains(&on)).then(|| ((on / long * f64::from(spans)) as u8).min(spans - 1))
    }

    /// Every tile whose middle lies on it, with its span.
    pub fn tiles(&self) -> Vec<((i32, i32), u8)> {
        let ([a, b], long) = (self.ends, self.long());
        let mut tiles: Vec<((i32, i32), u8)> = (0..=long.ceil() as i32)
            .flat_map(|k| {
                let on = f64::from(k) / long;
                let (q, r) = world_to_hex(a.0 + (b.0 - a.0) * on, a.1 + (b.1 - a.1) * on);
                (-3..=3).flat_map(move |dq: i32| ((-3).max(-3 - dq)..=3.min(3 - dq)).map(move |dr| (q + dq, r + dr)))
            })
            .filter_map(|(q, r)| Some(((q, r), self.span_at(hex_to_world(q, r))?)))
            .collect();
        tiles.sort_unstable();
        tiles.dedup();
        tiles
    }

    /// How far from its line the edge of the deck lies that a place is on the side of, less the
    /// place's own: how much further out the place would lie on that edge, in tiles.
    pub(crate) fn short_of_edge(&self, at: (f64, f64)) -> f64 {
        WIDE / 2.0 - self.along(at).1.abs()
    }
}

impl World {
    /// The tile of a deck that may lie over the column at (q, r): none where no bridge may go, or
    /// where the land has ground a walk from its height, or rock. None too where this world does
    /// not hold the islands it would have to know.
    pub fn deck(&self, q: i32, r: i32) -> Option<Deck> {
        self.crossed(q, r).and_then(|(crossing, span)| self.decked(&crossing, span, q, r))
    }

    /// The bridge that may cross the column at (q, r), and the span of it that would.
    pub(crate) fn crossed(&self, q: i32, r: i32) -> Option<(Crossing, u8)> {
        let at = hex_to_world(q, r);
        self.crossed_by((q, r), WIDE / 2.0, |crossing| Some((crossing, crossing.span_at(at)?)))
    }

    fn decked(&self, crossing: &Crossing, span: u8, q: i32, r: i32) -> Option<Deck> {
        let ground = crossing.ground();
        let tile = self.known(q, r)?;
        let mut floors = std::iter::once((tile.ground.z, None)).chain(tile.under.iter().map(|(floor, _)| (floor.ground.z, Some(floor.roof.z))));
        if floors.clone().any(|(z, _)| walked(z, ground.z)) {
            return None;
        }
        // The highest it lies over, with room for a body over the deck
        let (under, _) = floors.find(|&(z, _)| z < ground.z).filter(|&(_, roof)| roof.is_none_or(|roof| roof >= ground.z + HEADROOM))?;
        Some(Deck { of: crossing.of, span, ground, stands: ground.z - under <= HEADROOM })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{continent, WORLD_SEED};
    use std::collections::{HashMap, HashSet, VecDeque};

    /// The crossings of a few continents.
    fn crossings(world: &World) -> Vec<Crossing> {
        let mut regions = HashSet::new();
        let about = [(0, 0), (4000, -1000), (-5000, 2000), (1000, 6000)].into_iter().filter(|&(q, r)| regions.insert(continent::region(world.cell_at(q, r))));
        about.flat_map(|(q, r)| world.crossings(q, r)).collect()
    }

    /// Every tile of a bridge is one of its continent's region, which is where a tile's bridge is
    /// looked for, and no two bridges go over one tile.
    #[test]
    fn a_tile_has_one_bridge_and_finds_it() {
        let world = World::new(WORLD_SEED);
        let (mut over, mut looked) = (HashMap::new(), 0);
        for crossing in crossings(&world) {
            let region = continent::region(crossing.of[0]);
            assert_eq!(region, continent::region(crossing.of[1]));
            for (tile, span) in crossing.tiles() {
                assert_eq!(continent::region(world.cell_at(tile.0, tile.1)), region, "{tile:?} of {crossing:?}");
                assert_eq!(over.insert(tile, crossing.of), None, "{tile:?} is crossed twice, by {crossing:?}");
                assert_eq!(world.crossed(tile.0, tile.1), Some((crossing, span)));
                looked += 1;
            }
        }
        assert!(looked > 1000, "{looked} tiles");
    }

    /// A deck with all its spans laid is walked from the one landing to the other, and with any
    /// one of them left out that has a tile of its own it is not.
    #[test]
    fn a_whole_deck_joins_its_landings() {
        let world = World::new(WORLD_SEED);
        for crossing in crossings(&world).into_iter().step_by(6).take(4) {
            let decks: HashMap<(i32, i32), Deck> = crossing.tiles().into_iter().filter_map(|((q, r), _)| Some(((q, r), world.deck(q, r)?))).collect();
            let [from, to] = crossing.ends.map(|(x, y)| world_to_hex(x, y));
            let z = crossing.ground().z;
            let joined = |less: Option<u8>| {
                let floors = |(q, r): (i32, i32)| {
                    let tile = world.tile(q, r);
                    let own = std::iter::once(tile.ground.z).chain(tile.under.iter().map(|(floor, _)| floor.ground.z));
                    own.chain(decks.get(&(q, r)).filter(|deck| Some(deck.span) != less).map(|deck| deck.ground.z)).filter(|floor| (floor - z).abs() <= 3).collect::<Vec<i32>>()
                };
                let mut met: HashSet<((i32, i32), i32)> = floors(from).into_iter().map(|z| (from, z)).collect();
                let mut open: VecDeque<_> = met.iter().copied().collect();
                while let Some(((q, r), z)) = open.pop_front() {
                    for (dq, dr) in crate::island::DIRECTIONS {
                        let beside = (q + dq, r + dr);
                        for on in floors(beside).into_iter().filter(|&on| walked(on, z)) {
                            if qrz_far(beside, from).min(qrz_far(beside, to)) < 80 && met.insert((beside, on)) {
                                open.push_back((beside, on));
                            }
                        }
                    }
                }
                met.iter().any(|(at, _)| *at == to)
            };
            assert!(joined(None), "{crossing:?} joins nothing");
            for span in (0..crossing.spans()).filter(|span| crossing.tiles().iter().filter(|(_, on)| on == span).all(|(tile, _)| decks.contains_key(tile))) {
                assert!(!joined(Some(span)), "{crossing:?} is whole without span {span}");
            }
        }
    }

    fn qrz_far(a: (i32, i32), b: (i32, i32)) -> i32 {
        let (q, r) = (a.0 - b.0, a.1 - b.1);
        q.abs().max(r.abs()).max((q + r).abs())
    }

    /// The edges of a deck run by its line and not by the hexagons: every corner of its outline over
    /// the sea stands nearer the line than its hexagon's does, or as near.
    #[test]
    fn a_decks_edge_is_straight() {
        let world = World::new(WORLD_SEED);
        let (mut was, mut now, mut looked) = (0.0, 0.0, 0);
        for crossing in crossings(&world).into_iter().step_by(6).take(4) {
            for ((q, r), _) in crossing.tiles() {
                let on = |(dq, dr): (i32, i32)| world.deck(q + dq, r + dr).is_some();
                if !on((0, 0)) {
                    continue;
                }
                let bent = world.bends(q, r);
                let level = |(dq, dr): (i32, i32)| world.tile(q + dq, r + dr).ground.z;
                for (k, &[one, other]) in common::corner::CORNER_NEIGHBOURS.iter().enumerate() {
                    // A cliff on the sea's floor has the corner before the deck does
                    let levels = [(0, 0), one, other].map(level);
                    if on(one) && on(other) || levels.iter().any(|&z| z >= 0) || common::corner::parted(levels).is_some() {
                        continue;
                    }
                    let (x, y) = hex_to_world(q, r);
                    // A corner is told on the drawn plane, in radii: a twelfth of a turn on from this one
                    let off = |(dx, dz): (f32, f32)| {
                        let (dx, dz, (sine, cosine)) = (f64::from(dx), f64::from(dz), (std::f64::consts::PI / 6.0).sin_cos());
                        let scale = 1.0 / 3f64.sqrt();
                        crossing.short_of_edge((x + (dx * cosine + dz * sine) * scale, y + (dz * cosine - dx * sine) * scale)).abs()
                    };
                    let (hexagon, stands) = (off(common::corner::Bends::default().corners()[k]), off(bent.corners()[k]));
                    assert!(stands <= hexagon + 0.02, "corner {k} of ({q}, {r}) stands {stands:.2} off the edge, its hexagon's {hexagon:.2}");
                    (was, now, looked) = (was + hexagon * hexagon, now + stands * stands, looked + 1);
                }
            }
        }
        assert!(looked > 100 && now < was / 4.0, "{looked} corners stand {now:.2} off their edges, and their hexagons' {was:.2}");
    }
}
