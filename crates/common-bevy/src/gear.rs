//! What is worn gives: a piece is of a level and gives a few stats or none, each as
//! much as any other piece of its level does ([`Gives`]), so how many it gives
//! is how good it is, and which is whom it suits. What a wearer has of each
//! ([`Gear`]) goes by the level of each piece against its own ([`counts`]),
//! and is read beside what its build gives, by [`ActorAttributes`]: gear moves
//! stats and never an attribute, and what a piece gives asks nothing of the
//! build.
//!
//! [`ActorAttributes`]: crate::components::ActorAttributes

use serde::{Deserialize, Serialize};

use crate::{
    components::{equipment::{Equipment, Item}, Attribute},
    tuning::Tuning,
};

/// A stat a piece may give: an attribute's absolute or its contest, or one of
/// the three no build gives. Unbuilt: a commitment's.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
pub enum Stat {
    Constitution,
    Toughness,
    Repertoire,
    Study,
    Force,
    Impact,
    Grasp,
    Practice,
    Reserve,
    Intuition,
    Composure,
    Focus,
    /// How quickly blows and skills complete, and the rest behind a blow
    Haste,
    /// How often a hit is critical
    Precision,
    /// How fast the pool refills
    Recovery,
}

impl Stat {
    pub const ALL: [Stat; 15] = [
        Stat::Constitution, Stat::Toughness, Stat::Repertoire, Stat::Study, Stat::Force, Stat::Impact, Stat::Grasp, Stat::Practice,
        Stat::Reserve, Stat::Intuition, Stat::Composure, Stat::Focus, Stat::Haste, Stat::Precision, Stat::Recovery,
    ];

    /// The number a store keeps the stat by. It is given once: a stat renamed
    /// or reworked keeps it, a new one takes the next never used, and a
    /// removed one's is never given again.
    pub fn id(self) -> u32 {
        match self {
            Stat::Constitution => 1,
            Stat::Toughness => 2,
            Stat::Repertoire => 3,
            Stat::Study => 4,
            Stat::Force => 5,
            Stat::Impact => 6,
            Stat::Grasp => 7,
            Stat::Practice => 8,
            Stat::Reserve => 9,
            Stat::Intuition => 10,
            Stat::Composure => 11,
            Stat::Focus => 12,
            Stat::Haste => 13,
            Stat::Precision => 14,
            Stat::Recovery => 15,
        }
    }

    /// The stat kept as `id`, or none where the game no longer has it.
    pub fn kept_as(id: u32) -> Option<Stat> {
        Stat::ALL.into_iter().find(|stat| stat.id() == id)
    }

    /// The attribute whose absolute or contest it is; none for one no build
    /// gives.
    pub fn attribute(self) -> Option<Attribute> {
        Some(match self {
            Stat::Constitution | Stat::Toughness => Attribute::Vitality,
            Stat::Repertoire | Stat::Study => Attribute::Knowledge,
            Stat::Force | Stat::Impact => Attribute::Power,
            Stat::Grasp | Stat::Practice => Attribute::Technique,
            Stat::Reserve | Stat::Intuition => Attribute::Talent,
            Stat::Composure | Stat::Focus => Attribute::Resolve,
            Stat::Haste | Stat::Precision | Stat::Recovery => return None,
        })
    }

    /// Whether it is its attribute's contest.
    fn contests(self) -> bool {
        matches!(self, Stat::Toughness | Stat::Study | Stat::Impact | Stat::Practice | Stat::Intuition | Stat::Focus)
    }

    /// The stat that is `attribute`'s contest.
    pub fn contest_of(attribute: Attribute) -> Stat {
        Stat::ALL.into_iter().find(|stat| stat.contests() && stat.attribute() == Some(attribute)).expect("every attribute has a contest")
    }

    pub fn name(self) -> &'static str {
        match (self, self.attribute()) {
            (Stat::Haste, _) => "Haste",
            (Stat::Precision, _) => "Precision",
            (_, Some(attribute)) if self.contests() => attribute.contest(),
            (_, Some(attribute)) => attribute.absolute(),
            _ => "Recovery",
        }
    }

    /// What one piece of its wearer's own level adds, as the wearer's panel
    /// counts that stat: a share, but for health, load and the pool.
    pub fn line(self, tuning: &Tuning) -> f32 {
        match self {
            Stat::Constitution => tuning.gear_constitution,
            Stat::Repertoire => tuning.gear_repertoire,
            Stat::Force => tuning.gear_force,
            Stat::Grasp => tuning.gear_grasp,
            Stat::Reserve => tuning.gear_reserve,
            Stat::Composure => tuning.gear_composure,
            Stat::Haste => tuning.gear_haste,
            Stat::Precision => tuning.gear_precision,
            Stat::Recovery => tuning.gear_recovery,
            _ => tuning.gear_contest,
        }
    }

    /// Whether what it adds is so many of something and no share.
    pub fn is_amount(self) -> bool {
        matches!(self, Stat::Constitution | Stat::Repertoire | Stat::Reserve)
    }
}

/// The most stats one piece gives.
pub const MOST: u32 = 4;

/// Which stats a piece gives, each once.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
pub struct Gives(u16);

impl Gives {
    pub const NONE: Gives = Gives(0);

    pub fn with(self, stat: Stat) -> Gives {
        Gives(self.0 | 1 << stat as u16)
    }

    pub fn has(self, stat: Stat) -> bool {
        self.0 & 1 << stat as u16 != 0
    }

    /// Each stat it gives, in the order of [`Stat::ALL`].
    pub fn stats(self) -> impl Iterator<Item = Stat> {
        Stat::ALL.into_iter().filter(move |&stat| self.has(stat))
    }

    /// How many it gives, which is how good the piece is: none to [`MOST`].
    pub fn quality(self) -> u32 {
        self.0.count_ones()
    }
}

impl FromIterator<Stat> for Gives {
    fn from_iter<T: IntoIterator<Item = Stat>>(stats: T) -> Self {
        stats.into_iter().fold(Gives::NONE, Gives::with)
    }
}

/// How much of what a piece of `level` gives counts for a wearer of `own`: all
/// of it at the wearer's level, less for each level short, and past it more,
/// each level adding less than the last and never twice as much. Leaned by the
/// level's own weight in a fight (`Tuning::level_gap`), so a piece falls behind
/// as its wearer's foes get ahead.
pub fn counts(tuning: &Tuning, level: u32, own: u32) -> f32 {
    let weight = tuning.level_gap.powi(level as i32 - own as i32);
    2.0 * weight / (1.0 + weight)
}

/// How many pieces' worth of each stat it gives `item` gives a wearer of `level`.
/// A piece that fills two slots gives as two pieces do, or whoever wears one goes
/// short.
pub fn worth(tuning: &Tuning, item: Item, level: u32) -> f32 {
    counts(tuning, item.level as u32, level) * item.piece.slots().len() as f32
}

/// What everything an actor wears gives it: of each stat, how many pieces of
/// its own level would give as much, in hundredths, which both sides read the
/// same.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct Gear([u16; Stat::ALL.len()]);

impl Gear {
    /// What `worn` gives a wearer of `level`.
    pub fn of(tuning: &Tuning, worn: &Equipment, level: u32) -> Gear {
        let mut gear = Gear::default();
        for item in worn.items() {
            let share = (worth(tuning, item, level) * 100.0).round() as u16;
            for stat in item.gives.stats() {
                gear.0[stat as usize] += share;
            }
        }
        gear
    }

    /// How many pieces' worth of `stat` it gives.
    pub fn pieces(&self, stat: Stat) -> f32 {
        self.0[stat as usize] as f32 / 100.0
    }

    /// What it adds to `stat`, as [`Stat::line`] counts it.
    pub fn adds(&self, tuning: &Tuning, stat: Stat) -> f32 {
        self.pieces(stat) * stat.line(tuning)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::equipment::{Piece, Slot};

    /// A player in `pieces`, each of `level` and giving `stats`.
    fn worn(pieces: &[&str], level: u8, stats: &[Stat]) -> Equipment {
        let mut worn = Equipment::default();
        for name in pieces {
            worn.wear(Item { level, gives: stats.iter().copied().collect(), ..Item::of(Piece::named(name), 0) });
        }
        worn
    }

    #[test]
    fn a_stat_is_kept_by_a_number_of_its_own() {
        let ids: std::collections::HashSet<u32> = Stat::ALL.into_iter().map(Stat::id).collect();
        assert_eq!(ids.len(), Stat::ALL.len());
        assert!(Stat::ALL.into_iter().all(|stat| Stat::kept_as(stat.id()) == Some(stat)));
    }

    #[test]
    fn every_attribute_has_two_and_three_are_no_ones() {
        for attribute in Attribute::ALL {
            let own: Vec<Stat> = Stat::ALL.into_iter().filter(|stat| stat.attribute() == Some(attribute)).collect();
            assert!(own.len() == 2 && own.iter().filter(|stat| stat.contests()).count() == 1, "{attribute:?}: {own:?}");
            assert_eq!(Stat::contest_of(attribute).name(), attribute.contest());
        }
        assert_eq!(Stat::ALL.into_iter().filter(|stat| stat.attribute().is_none()).count(), 3);
    }

    #[test]
    fn a_piece_is_as_good_as_it_gives_stats() {
        let gives: Gives = [Stat::Force, Stat::Haste, Stat::Force].into_iter().collect();
        assert_eq!((gives.quality(), gives.stats().collect::<Vec<_>>()), (2, vec![Stat::Force, Stat::Haste]), "none twice");
        assert_eq!(Gives::NONE.quality(), 0);
    }

    /// Whole at its wearer's level, it falls off below and gains less and less
    /// above, by the gap alone.
    #[test]
    fn a_piece_counts_by_its_level_against_its_wearers() {
        let tuning = Tuning::DEFAULT;
        let at = |level: u32| counts(&tuning, level, 20);
        assert_eq!(at(20), 1.0);
        assert!((1..60).all(|level| at(level) < at(level + 1)) && at(200) <= 2.0);
        assert!(at(21) - at(20) > at(26) - at(25), "each level over adds less than the last");
        assert!((counts(&tuning, 5, 8) - counts(&tuning, 25, 28)).abs() < 1e-6, "only the gap counts");
    }

    #[test]
    fn what_is_worn_adds_up() {
        let tuning = Tuning::DEFAULT;
        let both = worn(&["ranger-vest", "ranger-hood"], 10, &[Stat::Force, Stat::Haste]);
        let gear = Gear::of(&tuning, &both, 10);
        assert_eq!((gear.pieces(Stat::Force), gear.pieces(Stat::Haste), gear.pieces(Stat::Study)), (2.0, 2.0, 0.0));
        assert!(Gear::of(&tuning, &both, 14).pieces(Stat::Force) < 2.0, "outgrown");
        assert_eq!(Gear::of(&tuning, &worn(&["ranger-vest"], 10, &[]), 10), Gear::default(), "a plain piece gives nothing");
    }

    /// A cuirass fills the waist, where a vest's wearer has a girdle to wear.
    #[test]
    fn one_piece_in_two_slots_gives_as_two() {
        let tuning = Tuning::DEFAULT;
        let heavy = worn(&["sentinel-cuirass"], 10, &[Stat::Force]);
        assert_eq!(heavy.worn(Slot::Waist), heavy.worn(Slot::Torso));
        assert_eq!(Gear::of(&tuning, &heavy, 10), Gear::of(&tuning, &worn(&["ranger-vest", "ranger-girdle"], 10, &[Stat::Force]), 10));
    }
}
