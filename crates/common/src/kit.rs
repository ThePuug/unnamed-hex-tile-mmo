//! Everything worn or wielded, as the asset build declares it
//! (`models/kit.json`): the sets, the pieces of each, and the colourings
//! of a set. A set is pieces designed together, or one weapon, known by
//! its shape. A piece's file holds the shapes it is cut in, its faces take
//! materials named for what they are ([`MATERIALS`]), and a colouring says
//! what each of those is, so any cut is drawn in any of its set's
//! colourings.

use serde::{Deserialize, Serialize};

use crate::gathering::Material;

/// Where on a body a piece goes, one piece to each.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub enum Slot {
    Head,
    Torso,
    Hands,
    Waist,
    Legs,
    Feet,
    MainHand,
    OffHand,
}

impl Slot {
    pub const ALL: [Slot; 8] = [Slot::Head, Slot::Torso, Slot::Hands, Slot::Waist, Slot::Legs, Slot::Feet, Slot::MainHand, Slot::OffHand];
    /// The slots a garment goes in, down the body; the rest are held.
    pub const BODY: [Slot; 6] = [Slot::Head, Slot::Torso, Slot::Hands, Slot::Waist, Slot::Legs, Slot::Feet];

    pub fn name(self) -> &'static str {
        match self {
            Slot::Head => "Head",
            Slot::Torso => "Torso",
            Slot::Hands => "Hands",
            Slot::Waist => "Waist",
            Slot::Legs => "Legs",
            Slot::Feet => "Feet",
            Slot::MainHand => "Main\nhand",
            Slot::OffHand => "Off\nhand",
        }
    }

    /// Its place in [`Slot::ALL`].
    pub fn index(self) -> usize {
        self as usize
    }
}

/// What a set is: an armour's weight, or what kind of thing is held. A
/// map is held, and charts the ground round its holder. A base set's
/// pieces are what a body shows in the slots nothing is worn in, and hair,
/// a beard, a tail and a marking are of its look ([`crate::look`]): none is
/// an item of anyone's ([`Kind::is_item`]).
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum Kind {
    Base,
    Hair,
    Beard,
    Tail,
    Marking,
    Light,
    Medium,
    Heavy,
    Sword,
    Axe,
    Mace,
    /// Strapped to the forearm.
    Shield,
    /// Held in the fist by a grip, and lighter than a shield. One parry serves
    /// both.
    Buckler,
    Map,
}

impl Kind {
    /// Whether a piece of such a set is something a player owns, wears,
    /// bags or drops, and not of the body itself.
    pub fn is_item(self) -> bool {
        !matches!(self, Kind::Base | Kind::Hair | Kind::Beard | Kind::Tail | Kind::Marking)
    }

    /// Whether such a set is armour, of whatever weight: a dress for the
    /// whole body.
    pub fn is_armour(self) -> bool {
        matches!(self, Kind::Light | Kind::Medium | Kind::Heavy)
    }

    /// Whether such a set is a weapon, held in the main hand to strike with.
    pub fn is_weapon(self) -> bool {
        matches!(self, Kind::Sword | Kind::Axe | Kind::Mace)
    }

    /// Whether such a set is held in the off hand to parry with.
    pub fn is_guard(self) -> bool {
        matches!(self, Kind::Shield | Kind::Buckler)
    }

    /// What such a piece is made of, as it is taken apart and bettered; none
    /// for what is neither.
    pub fn made_of(self) -> Option<Material> {
        Some(match self {
            Kind::Light => Material::Fibre,
            Kind::Medium => Material::Hide,
            Kind::Heavy | Kind::Sword | Kind::Axe | Kind::Mace => Material::Metal,
            Kind::Shield | Kind::Buckler => Material::Softwood,
            Kind::Map | Kind::Base | Kind::Hair | Kind::Beard | Kind::Tail | Kind::Marking => return None,
        })
    }
}

/// A colour, linear RGB, to each of [`MATERIALS`].
pub type Colouring = [[f32; 3]; MATERIALS.len()];

/// One set of the kit, and every colouring of it the build ships; `cuts`, what
/// each cut of its pieces after the first, the common one, is called.
#[derive(Debug)]
pub struct Set {
    pub name: &'static str,
    pub kind: Kind,
    pub cuts: &'static [&'static str],
    pub colourings: &'static [Colouring],
}

impl Set {
    /// What `colouring` of this set, a place in its own, turns the
    /// material a glTF names `material`; none for one that is not of the
    /// kit, which keeps the colour its file gives it.
    pub fn colour(&self, colouring: usize, material: &str) -> Option<[f32; 3]> {
        MATERIALS.iter().position(|name| *name == material).map(|at| self.colourings[colouring][at])
    }
}

/// One piece of the kit: `id`, the number a store keeps it by, the
/// piece's own through any rename and never another's; `name`, the stem
/// of `models/<name>-<actor>.glb`; `set`, its set's place in [`SETS`];
/// `fills`, every slot it takes, its own first; `shapes`, how many glTF
/// scenes its file holds, each a cut of it;
/// `wearers`, the bodies it is cut for, each a file of its own; `shuts`,
/// whether it closes over the face, so that nothing of it is seen.
#[derive(Debug)]
pub struct Piece {
    pub id: u32,
    pub name: &'static str,
    pub set: usize,
    pub fills: &'static [Slot],
    pub shapes: u8,
    pub wearers: &'static [&'static str],
    pub shuts: bool,
}

include!(concat!(env!("OUT_DIR"), "/kit.rs"));

#[cfg(test)]
mod tests {
    use super::*;

    /// A seed has two bits for the cut and three for the colouring, and
    /// wraps at how many there are: none, or more than those say, and an
    /// item is drawn wrong or not at all.
    #[test]
    fn a_seed_can_say_every_cut_and_every_colouring() {
        assert!(!SETS.is_empty());
        for set in SETS {
            assert!((1..=8).contains(&set.colourings.len()), "{}", set.name);
        }
        for piece in PIECES {
            assert!((1..=4).contains(&piece.shapes), "{}", piece.name);
        }
    }

    #[test]
    fn piece_names_are_distinct_asset_stems() {
        let names: Vec<&str> = PIECES.iter().map(|p| p.name).collect();
        for name in &names {
            assert!(name.chars().all(|c| c.is_ascii_lowercase() || c == '-'), "{name}");
        }
        let mut unique = names.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), names.len());
    }

    /// Every piece goes somewhere, has a shape, and is of a set.
    #[test]
    fn every_piece_is_whole() {
        assert!(PIECES.len() <= u8::MAX as usize + 1);
        for piece in PIECES {
            assert!(!piece.fills.is_empty() && piece.shapes > 0 && piece.set < SETS.len(), "{}", piece.name);
            assert_eq!(SETS[piece.set].cuts.len(), piece.shapes as usize - 1, "{}: each cut but the common one is called something", piece.name);
        }
    }

    /// An armour set dresses a whole body: between them its pieces fill
    /// every slot a garment goes in, each once.
    #[test]
    fn an_armour_set_fills_the_body() {
        for (at, set) in SETS.iter().enumerate().filter(|(_, s)| s.kind.is_armour()) {
            let mut filled: Vec<Slot> = PIECES.iter().filter(|p| p.set == at).flat_map(|p| p.fills.iter().copied()).collect();
            filled.sort_by_key(|s| s.index());
            assert_eq!(filled, Slot::BODY, "{}", set.name);
        }
    }
}
