//! Which biome an island is of, and what grows in each.
//!
//! **A biome is all that an island's character is not** ([`crate::compose`]): the
//! colour of its ground, its rock, what grows on it and how tall it stands, and never
//! its shape. It is drawn with no regard to the character, so every shape comes in
//! every biome, and is that shape however tall ([`raise`]).
//!
//! **An island is of one biome whole, and a few islands beside each other are of the
//! same.** The cells are parted into regions of seven, a third of them open sea, so
//! the shape of the land changes at every crossing and the biome at every few. Drawn
//! for each island alone, all of them would be in sight from anywhere.
//!
//! **No two regions beside each other are alike.** They are parted into three lots, as
//! the cells are for the forms, and each lot draws from its own. Those most like each
//! other are in one lot, so what meets is always a contrast.
//!
//! What grows in one is scarce in another, wood and stone with it: a biome is under no
//! duty to hold what a hub is built of.

use common::{Biome, HexLattice};

use crate::island::{draw, Cavern, Kind, Point};
use crate::noise::hash_channel_f64;
use crate::CellId;

/// How many rings of cells about its middle one a region is.
const REGION: u32 = 1;

/// The biomes, a lot to a region.
const BIOMES: [&[Biome]; 3] = [&[Biome::Meadow, Biome::Marsh], &[Biome::Pinewood, Biome::Highland], &[Biome::Savanna, Biome::Desert, Biome::Cinder]];

/// The biome of the island in `cell`, sea or land.
pub fn biome(cell: CellId, seed: u64) -> Biome {
    let region = HexLattice::new(REGION).cell_id(cell.0, cell.1);
    let lot = BIOMES[(region.0 - region.1).rem_euclid(3) as usize];
    lot[(hash_channel_f64(region.0 as i64, region.1 as i64, seed ^ draw::BIOME, 0) * lot.len() as f64) as usize]
}

/// What grows in a biome.
pub(crate) struct Growth {
    /// The share of landings and crags whose land is wooded.
    pub wooded: f64,
    /// How thick a wood the open ground is as good as.
    pub open: f64,
    /// The share of what grows that is trees, the rest brush, and the share of the
    /// trees that are pines, the rest deciduous.
    pub trees: f64,
    pub pines: f64,
}

pub(crate) fn growth(biome: Biome) -> Growth {
    let grows = |wooded, open, trees, pines| Growth { wooded, open, trees, pines };
    match biome {
        Biome::Meadow => grows(0.2, 0.025, 0.5, 0.15),
        Biome::Marsh => grows(0.5, 0.06, 0.6, 0.0),
        Biome::Pinewood => grows(0.5, 0.04, 0.6, 0.95),
        Biome::Highland => grows(0.05, 0.05, 0.08, 1.0),
        Biome::Savanna => grows(0.04, 0.03, 0.3, 0.0),
        Biome::Desert => grows(0.0, 0.02, 0.0, 0.0),
        Biome::Cinder => grows(0.06, 0.015, 0.5, 1.0),
    }
}

/// How tall a biome's islands stand, over what their characters draw.
fn tall(biome: Biome) -> f64 {
    match biome {
        Biome::Marsh => 0.4,
        Biome::Savanna => 0.6,
        Biome::Meadow | Biome::Desert => 1.0,
        Biome::Pinewood => 1.3,
        Biome::Cinder => 1.5,
        Biome::Highland => 2.0,
    }
}

/// Stands every point as tall as `biome` has it, those in the rock with those on it:
/// one height for the whole cloud, or an island would be another shape and not a
/// taller one.
pub(crate) fn raise(points: &mut [Point], caverns: &mut [Cavern], biome: Biome) {
    let landings = caverns.iter_mut().flat_map(|cavern| &mut cavern.chambers).map(|chamber| &mut chamber.landing);
    for point in points.iter_mut().chain(landings) {
        point.z *= tall(biome);
    }
}

/// How far a wood spreads from its point at the least and the most, in tiles.
const WOOD: [f64; 2] = [35.0, 90.0];

/// Has the land of some of `points` wooded, as many as `biome` has, by `h`, a number
/// from none to one for each channel. A peak's never is, nor a spring's.
pub(crate) fn wood(points: &mut [Point], biome: Biome, h: &impl Fn(u64) -> f64) {
    let wooded = growth(biome).wooded;
    for (k, point) in points.iter_mut().enumerate().filter(|(_, p)| !matches!(p.kind, Kind::Peak | Kind::Spring)) {
        let share = h(draw::WOODS + k as u64);
        if share < wooded {
            point.wood = WOOD[0] + (WOOD[1] - WOOD[0]) * share / wooded;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::island::{character, DIRECTIONS};
    use crate::WORLD_SEED;

    fn cells() -> impl Iterator<Item = CellId> {
        (-40..40).flat_map(|q| (-40..40).map(move |r| (q, r)))
    }

    /// Where two islands beside each other are of two biomes, those are of two lots.
    #[test]
    fn two_that_meet_are_a_contrast() {
        let lot = |biome: Biome| BIOMES.iter().position(|lot| lot.contains(&biome));
        for (q, r) in cells() {
            let own = biome((q, r), WORLD_SEED);
            for (dq, dr) in DIRECTIONS {
                let other = biome((q + dq, r + dr), WORLD_SEED);
                assert!(own == other || lot(own) != lot(other), "({q}, {r}) is {own:?} beside {other:?}");
            }
        }
    }

    /// Every biome is somewhere, and each comes in every form and with every lead.
    #[test]
    fn every_shape_comes_in_every_biome() {
        let mut met = std::collections::HashMap::<Biome, (Vec<_>, Vec<_>)>::new();
        for cell in cells() {
            let what = character(cell, WORLD_SEED);
            let (forms, leads) = met.entry(biome(cell, WORLD_SEED)).or_default();
            if !forms.contains(&what.form) {
                forms.push(what.form);
            }
            if !leads.contains(&what.lead) {
                leads.push(what.lead);
            }
        }
        for biome in Biome::ALL {
            let (forms, leads) = met.get(&biome).map_or((0, 0), |(forms, leads)| (forms.len(), leads.len()));
            assert_eq!((forms, leads), (7, 8), "{biome:?}");
        }
    }
}
