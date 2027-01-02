//! What is worn gives: a piece is of a level and gives a few stats or none, each
//! as much as any other piece of its level does ([`Gives`]), so how many it gives
//! is how good it is. Which they are is its suffix, one of a few combinations
//! declared here ([`Suffix`]) and no other. What a wearer has of each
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

/// What stats a piece gives, in the order it comes to them as it is better: the
/// one thing that says which go together. Each is what one way to fight wants,
/// of a build that leads with one attribute and has a second behind it. It leads
/// with a stat of the first, whose creatures leave it, and each stat an attribute
/// has leads one.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
pub enum Suffix {
    Bear,
    Owl,
    Bull,
    Viper,
    Swallow,
    Tortoise,
    Wolf,
    Raven,
    Falcon,
    Spider,
    Lynx,
    Heron,
}

impl Suffix {
    pub const ALL: [Suffix; 12] = [
        Suffix::Bear, Suffix::Owl, Suffix::Bull, Suffix::Viper, Suffix::Swallow, Suffix::Tortoise,
        Suffix::Wolf, Suffix::Raven, Suffix::Falcon, Suffix::Spider, Suffix::Lynx, Suffix::Heron,
    ];

    /// The number a store keeps the suffix by. It is given once: a suffix
    /// renamed or given other stats keeps it, a new one takes the next never
    /// used, and a removed one's is never given again.
    pub fn id(self) -> u32 {
        match self {
            Suffix::Bear => 1,
            Suffix::Owl => 2,
            Suffix::Bull => 3,
            Suffix::Viper => 4,
            Suffix::Swallow => 5,
            Suffix::Tortoise => 6,
            Suffix::Wolf => 7,
            Suffix::Raven => 8,
            Suffix::Falcon => 9,
            Suffix::Spider => 10,
            Suffix::Lynx => 11,
            Suffix::Heron => 12,
        }
    }

    /// The suffix kept as `id`, or none where the game no longer has it.
    pub fn kept_as(id: u32) -> Option<Suffix> {
        Suffix::ALL.into_iter().find(|suffix| suffix.id() == id)
    }

    /// Its stats, each once, the first the first a piece gives.
    pub fn stats(self) -> [Stat; MOST as usize] {
        match self {
            // Vitality, with Power behind it and with Technique
            Suffix::Bear => [Stat::Constitution, Stat::Force, Stat::Haste, Stat::Impact],
            Suffix::Wolf => [Stat::Toughness, Stat::Grasp, Stat::Constitution, Stat::Practice],
            // Knowledge, with Power and with Resolve
            Suffix::Raven => [Stat::Repertoire, Stat::Force, Stat::Reserve, Stat::Impact],
            Suffix::Owl => [Stat::Study, Stat::Composure, Stat::Recovery, Stat::Toughness],
            // Power, with Talent and with Resolve
            Suffix::Falcon => [Stat::Force, Stat::Reserve, Stat::Precision, Stat::Intuition],
            Suffix::Bull => [Stat::Impact, Stat::Focus, Stat::Force, Stat::Composure],
            // Technique, with Talent and with Knowledge
            Suffix::Viper => [Stat::Grasp, Stat::Recovery, Stat::Haste, Stat::Intuition],
            Suffix::Spider => [Stat::Practice, Stat::Repertoire, Stat::Grasp, Stat::Haste],
            // Talent, with Knowledge and with Vitality
            Suffix::Lynx => [Stat::Reserve, Stat::Repertoire, Stat::Precision, Stat::Study],
            Suffix::Swallow => [Stat::Intuition, Stat::Constitution, Stat::Haste, Stat::Precision],
            // Resolve, with Technique and with Vitality
            Suffix::Heron => [Stat::Composure, Stat::Practice, Stat::Recovery, Stat::Haste],
            Suffix::Tortoise => [Stat::Focus, Stat::Toughness, Stat::Constitution, Stat::Study],
        }
    }

    /// Every suffix a creature that builds `attribute` leaves: each that leads
    /// with a stat of it.
    pub fn of(attribute: Attribute) -> impl Iterator<Item = Suffix> {
        Suffix::ALL.into_iter().filter(move |suffix| suffix.stats()[0].attribute() == Some(attribute))
    }

    /// What follows a piece's own name.
    pub fn name(self) -> &'static str {
        match self {
            Suffix::Bear => "of the Bear",
            Suffix::Owl => "of the Owl",
            Suffix::Bull => "of the Bull",
            Suffix::Viper => "of the Viper",
            Suffix::Swallow => "of the Swallow",
            Suffix::Tortoise => "of the Tortoise",
            Suffix::Wolf => "of the Wolf",
            Suffix::Raven => "of the Raven",
            Suffix::Falcon => "of the Falcon",
            Suffix::Spider => "of the Spider",
            Suffix::Lynx => "of the Lynx",
            Suffix::Heron => "of the Heron",
        }
    }
}

/// What a piece gives: so many of its suffix's stats, the first of them, or
/// nothing and no suffix.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
pub struct Gives(Option<(Suffix, u8)>);

impl Gives {
    pub const NONE: Gives = Gives(None);

    /// The first `quality` stats of `suffix`, [`MOST`] at most.
    pub fn new(suffix: Suffix, quality: u32) -> Gives {
        Gives((quality > 0).then_some((suffix, quality.min(MOST) as u8)))
    }

    /// None for a piece that gives nothing.
    pub fn suffix(self) -> Option<Suffix> {
        self.0.map(|(suffix, _)| suffix)
    }

    /// How many it gives, which is how good the piece is: none to [`MOST`].
    pub fn quality(self) -> u32 {
        self.0.map_or(0, |(_, quality)| quality as u32)
    }

    /// Each stat it gives, in its suffix's order.
    pub fn stats(self) -> impl Iterator<Item = Stat> {
        self.0.into_iter().flat_map(|(suffix, quality)| suffix.stats().into_iter().take(quality as usize))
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
        worn.items().flat_map(|item| item.gives.stats().map(move |stat| (stat, worth(tuning, item, level)))).collect()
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

/// So many pieces' worth of each stat, added up.
impl FromIterator<(Stat, f32)> for Gear {
    fn from_iter<T: IntoIterator<Item = (Stat, f32)>>(given: T) -> Self {
        given.into_iter().fold(Gear::default(), |mut gear, (stat, pieces)| {
            gear.0[stat as usize] += (pieces * 100.0).round() as u16;
            gear
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::equipment::{Piece, Slot};

    /// A player in `pieces`, each of `level` and giving `gives`.
    fn worn(pieces: &[&str], level: u8, gives: Gives) -> Equipment {
        let mut worn = Equipment::default();
        for name in pieces {
            worn.wear(Item { level, gives, ..Item::of(Piece::named(name), 0) });
        }
        worn
    }

    /// Every combination is kept by a number of its own and gives no stat twice;
    /// and each stat an attribute has leads one, so its creatures leave two, and
    /// there is no stat that none gives.
    #[test]
    fn every_suffix_is_whole_and_some_creature_leaves_it() {
        let ids: std::collections::HashSet<u32> = Suffix::ALL.into_iter().map(Suffix::id).collect();
        let names: std::collections::HashSet<&str> = Suffix::ALL.into_iter().map(Suffix::name).collect();
        assert_eq!((ids.len(), names.len()), (Suffix::ALL.len(), Suffix::ALL.len()));
        for suffix in Suffix::ALL {
            assert_eq!(Suffix::kept_as(suffix.id()), Some(suffix));
            let stats: std::collections::HashSet<Stat> = suffix.stats().into_iter().collect();
            assert_eq!(stats.len(), MOST as usize, "{suffix:?}");
        }
        for stat in Stat::ALL {
            let leads = Suffix::ALL.into_iter().filter(|suffix| suffix.stats()[0] == stat).count();
            assert_eq!(leads, stat.attribute().is_some() as usize, "{stat:?}");
            assert!(Suffix::ALL.into_iter().any(|suffix| suffix.stats().contains(&stat)), "{stat:?}");
        }
        assert_eq!(Attribute::ALL.into_iter().flat_map(Suffix::of).count(), Suffix::ALL.len());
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

    /// A better piece gives all a lesser one of its suffix does, and one more.
    #[test]
    fn a_piece_is_as_good_as_it_gives_stats() {
        for suffix in Suffix::ALL {
            let gives = |quality: u32| Gives::new(suffix, quality).stats().collect::<Vec<_>>();
            for quality in 0..=MOST {
                assert_eq!(gives(quality), suffix.stats()[..quality as usize]);
                assert_eq!(Gives::new(suffix, quality).quality(), quality);
            }
            assert_eq!(Gives::new(suffix, MOST + 3), Gives::new(suffix, MOST));
            assert_eq!(Gives::new(suffix, 0), Gives::NONE, "one that gives nothing has no suffix");
        }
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
        let both = worn(&["ranger-vest", "ranger-hood"], 10, Gives::new(Suffix::Bull, 2));
        let [first, second, third, _] = Suffix::Bull.stats();
        let gear = Gear::of(&tuning, &both, 10);
        assert_eq!((gear.pieces(first), gear.pieces(second), gear.pieces(third)), (2.0, 2.0, 0.0));
        assert!(Gear::of(&tuning, &both, 14).pieces(first) < 2.0, "outgrown");
        assert_eq!(Gear::of(&tuning, &worn(&["ranger-vest"], 10, Gives::NONE), 10), Gear::default(), "a common piece gives nothing");
    }

    /// A cuirass fills the waist, where a vest's wearer has a girdle to wear.
    #[test]
    fn one_piece_in_two_slots_gives_as_two() {
        let tuning = Tuning::DEFAULT;
        let bull = Gives::new(Suffix::Bull, 1);
        let heavy = worn(&["sentinel-cuirass"], 10, bull);
        assert_eq!(heavy.worn(Slot::Waist), heavy.worn(Slot::Torso));
        assert_eq!(Gear::of(&tuning, &heavy, 10), Gear::of(&tuning, &worn(&["ranger-vest", "ranger-girdle"], 10, bull), 10));
    }
}
