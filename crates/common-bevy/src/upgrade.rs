//! What a piece of equipment comes apart into ([`salvaged`]), and what it takes
//! to better one ([`Upgrade`]): the one rule the server does either by and the
//! client offers it by. Both go by what the piece is made of and by components,
//! which nothing but a piece taken apart gives. A piece that fills two slots
//! gives and takes as two pieces do, as it does for its wearer (`gear::worth`).

use common::{Material, Stack, Stackable};
use serde::{Deserialize, Serialize};

use crate::{
    components::equipment::Item,
    gear::Gives,
    settings::{Setting, Settings},
};

/// One of what `item` is made of for each slot it fills, and `components` for
/// each; none for one that is made of nothing, a map.
fn stacks(item: Item, components: u32) -> Option<Vec<Stack>> {
    let slots = item.piece.slots().len() as u32;
    let of = |material, count| Stack { kind: Stackable::Material(material), count };
    Some([of(item.piece.set().kind.made_of()?, slots), of(Material::Component, components * slots)].into_iter().filter(|stack| stack.count > 0).collect())
}

/// What `item` comes apart into: what it is made of, a component for each of its
/// levels, and as many again for each stat it gives. None for one that does not
/// come apart.
pub fn salvaged(item: Item) -> Option<Vec<Stack>> {
    stacks(item, item.level as u32 * (1 + item.gives.quality()))
}

/// One way to better a piece that gives something. One that gives nothing has no
/// suffix to say what more of it there is.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum Upgrade {
    /// Its next level, which is never past its owner's
    Level,
    /// The next stat of its suffix
    Stat,
}

impl Upgrade {
    pub const ALL: [Upgrade; 2] = [Upgrade::Level, Upgrade::Stat];

    /// What it makes of `item`, one of an owner of `level`, and all it takes;
    /// none where there is no more of it to have.
    pub fn of(self, item: Item, level: u32, settings: &Settings) -> Option<(Item, Vec<Stack>)> {
        let suffix = item.gives.suffix()?;
        let own = item.level as u32;
        let (better, components) = match self {
            Upgrade::Level => {
                let next = (own + 1).min(level);
                (Item { level: next.try_into().ok()?, ..item }, (next as f32 * settings.share(Setting::UpgradeLevel)).ceil() as u32)
            }
            Upgrade::Stat => {
                let gives = Gives::new(suffix, item.gives.quality() + 1);
                let price = match gives.quality() {
                    ..=2 => Setting::UpgradeSecond,
                    3 => Setting::UpgradeThird,
                    _ => Setting::UpgradeFourth,
                };
                (Item { gives, ..item }, own * settings.get(price) as u32)
            }
        };
        (better.level >= item.level && better != item).then_some(())?;
        Some((better, stacks(item, components)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{components::equipment::Piece, gear::{Suffix, MOST}};

    fn piece(name: &str, level: u8, quality: u32) -> Item {
        Item { level, gives: Gives::new(Suffix::Bear, quality), ..Item::of(Piece::named(name), 0) }
    }

    fn of(stacks: &[Stack], material: Material) -> u32 {
        stacks.iter().filter(|stack| stack.kind == Stackable::Material(material)).map(|stack| stack.count).sum()
    }

    /// Every piece that is worn for what it gives comes apart, and a better one
    /// into more; a map does not.
    #[test]
    fn a_piece_comes_apart_by_what_it_is_and_how_good_it_is() {
        for piece in Piece::all().filter(|piece| piece.set().kind.is_item()) {
            let kind = piece.set().kind;
            assert_eq!(salvaged(Item::of(piece, 0)).is_some(), kind.is_armour() || kind.is_weapon() || kind.is_guard(), "{}", piece.name());
        }
        let components = |level, quality| of(&salvaged(piece("ranger-vest", level, quality)).unwrap(), Material::Component);
        assert!((0..MOST).all(|quality| components(10, quality) < components(10, quality + 1)));
        assert!((1..30).all(|level| components(level, 2) < components(level + 1, 2)));
        assert_eq!(salvaged(Item::of(Piece::named("ranger-vest"), 0)).unwrap().len(), 1, "one of no level has no components in it");
    }

    /// A piece is bettered to its owner's level and its suffix's last stat, and
    /// no further; a common one not at all, and one found above its owner
    /// never down to it.
    #[test]
    fn a_piece_is_bettered_no_further_than_its_owner_and_its_suffix() {
        let settings = Settings::default();
        let to = |upgrade: Upgrade, item: Item, level: u32| upgrade.of(item, level, &settings).map(|(better, _)| (better.level, better.gives.quality()));
        assert_eq!(to(Upgrade::Level, piece("ranger-vest", 9, 1), 10), Some((10, 1)));
        assert_eq!(to(Upgrade::Level, piece("ranger-vest", 10, 1), 10), None);
        assert_eq!(to(Upgrade::Level, piece("ranger-vest", 12, 1), 10), None);
        assert_eq!(to(Upgrade::Stat, piece("ranger-vest", 12, 1), 10), Some((12, 2)));
        assert_eq!(to(Upgrade::Stat, piece("ranger-vest", 9, MOST), 10), None);
        assert!(Upgrade::ALL.into_iter().all(|upgrade| to(upgrade, piece("ranger-vest", 9, 0), 10).is_none()));
    }

    /// No piece comes apart into what bettering it took, or a player would turn
    /// one thing round and round; and what fills two slots goes as two.
    #[test]
    fn what_is_put_in_is_never_all_got_back() {
        let settings = Settings::default();
        for (upgrade, quality) in Upgrade::ALL.into_iter().flat_map(|upgrade| (1..MOST).map(move |quality| (upgrade, quality))) {
            let was = piece("ranger-vest", 9, quality);
            let (better, takes) = upgrade.of(was, 10, &settings).unwrap();
            let apart = |item| salvaged(item).unwrap();
            for material in [was.piece.set().kind.made_of().unwrap(), Material::Component] {
                assert!(of(&apart(better), material) < of(&apart(was), material) + of(&takes, material), "{upgrade:?} {quality} {material:?}");
            }
        }
        let (cuirass, leggings) = (piece("sentinel-cuirass", 9, 1), piece("sentinel-leggings", 9, 1));
        let twice = |stacks: Vec<Stack>| stacks.into_iter().map(|stack| Stack { count: 2 * stack.count, ..stack }).collect::<Vec<_>>();
        assert_eq!(salvaged(cuirass), salvaged(leggings).map(twice));
        assert_eq!(Upgrade::Stat.of(cuirass, 10, &settings).map(|(_, takes)| takes), Upgrade::Stat.of(leggings, 10, &settings).map(|(_, takes)| twice(takes)));
    }
}
