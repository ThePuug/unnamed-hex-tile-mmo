//! Loot: what an NPC leaves as it dies. An NPC holds nothing; its loot
//! enters play from the world as a pile where it stood: a beast's hide, anyone's
//! to take, and, of what a player fought, now and then a piece of equipment,
//! kept a while for one of those who did.
//!
//! What a piece is, is drawn as it falls. Its level is its creature's. Whether it
//! gives a stat at all is a chance, and whether one more is the same chance asked
//! again, so most are common and give none, each quality is so many times as rare
//! as the one below, and no list says what is where. The first is of the attribute
//! that creature builds, and any further one is any. What it looks like is the
//! land's: a continent has its own style of everything, mostly found in that
//! style's common cut and now and then in the one the island has for its own, so
//! a whole dress of one is long in the finding. The colouring is any.

use bevy::prelude::*;
use common::{
    kit::{Kind, Slot, SETS},
    Material, Stack, Stackable,
};
use common_bevy::{
    animal::Animal,
    archetype::EnemyArchetype,
    components::{
        entity_type::{actor::ActorIdentity, EntityType},
        equipment::{make, Item, Lot, Piece},
        position::Position,
        ActorAttributes, Attribute, Loc,
    },
    gear::{Gives, Stat, MOST},
    message::{Do, Event},
    settings::{Setting, Settings},
};
use combat::{dice::Dice, landing::Fought};

use crate::{
    resources::islands::Islands,
    systems::{
        economy::{Cause, Holder},
        gathering::Looters,
    },
};

/// The hide one of `kind` may leave as it dies, and the chance it does.
fn hide_of(kind: ActorIdentity) -> Option<(Stack, f32)> {
    let hide = |count| Stack { kind: Stackable::Material(Material::Hide), count };
    match kind {
        ActorIdentity::Npc(EnemyArchetype::Berserker) => Some((hide(1), 0.5)),
        ActorIdentity::Animal(Animal::Pig | Animal::Goat) => Some((hide(1), 0.75)),
        ActorIdentity::Animal(Animal::Puma) => Some((hide(2), 1.0)),
        _ => None,
    }
}

/// What a death of `kind` leaves of hide on `roll`, a share in `0..1`.
fn skinned(kind: ActorIdentity, roll: f32) -> Option<Stack> {
    hide_of(kind).filter(|&(_, chance)| roll < chance).map(|(stack, _)| stack)
}

/// How many pieces a death of `kind` leaves on `roll`, a share in `0..1`: one
/// by chance, and of a nest, which is struck down once in a long while and does
/// not strike back, so many for certain.
fn pieces(kind: ActorIdentity, settings: &Settings, roll: f32) -> usize {
    match kind {
        ActorIdentity::Nest(_) => settings.get(Setting::NestLoot).max(0) as usize,
        _ if kind.fights_as().is_some() => (roll < settings.share(Setting::LootChance)) as usize,
        _ => 0,
    }
}

/// The attribute that what dies as `kind` builds, or its nest's creatures do.
fn builds(kind: ActorIdentity) -> Option<Attribute> {
    let archetype = match kind {
        ActorIdentity::Nest(archetype) => archetype,
        _ => kind.fights_as()?,
    };
    Some(archetype.profile().build)
}

/// What a piece off a creature that builds `attribute` gives: while it comes up
/// `finer`, a chance, one stat more, the first of that attribute's own and the rest
/// of all there are. `draw` is a fresh share in `0..1` each time it is asked.
fn gives(attribute: Attribute, finer: f32, mut draw: impl FnMut() -> f32) -> Gives {
    let one_of = |gives: Gives, draw: f32, fits: &dyn Fn(Stat) -> bool| {
        let left: Vec<Stat> = Stat::ALL.into_iter().filter(|&stat| !gives.has(stat) && fits(stat)).collect();
        gives.with(left[((draw * left.len() as f32) as usize).min(left.len() - 1)])
    };
    let mut gives = Gives::NONE;
    while gives.quality() < MOST && draw() < finer {
        let first = gives == Gives::NONE;
        gives = one_of(gives, draw(), &|stat| !first || stat.attribute() == Some(attribute));
    }
    gives
}

/// The looks of a place: which set of each kind its continent has, and the cut
/// its island has for its own.
#[derive(Clone, Copy)]
struct Fashion {
    continent: (i32, i32),
    island: (i32, i32),
}

impl Fashion {
    /// That of the island `tile` is the ground of; none out at sea.
    fn of(islands: &Islands, tile: qrz::Qrz) -> Option<Fashion> {
        let island = islands.cell_of(tile.q, tile.r)?;
        Some(Fashion { continent: islands.continent_of(island), island })
    }

    /// The set of `kind` the continent has.
    fn set(&self, kind: Kind) -> &'static str {
        let sets: Vec<_> = SETS.iter().filter(|set| set.kind == kind).collect();
        let draw = common::cover::roll(self.continent.0, self.continent.1, kind as usize);
        sets[((draw * sets.len() as f64) as usize).min(sets.len() - 1)].name
    }

    /// The cut of `piece` the island has for its own: any but the common one,
    /// where it comes in another.
    fn cut(&self, piece: Piece) -> u8 {
        let others = piece.cuts() - 1;
        if others == 0 {
            return 0;
        }
        1 + ((common::cover::roll(self.island.0, self.island.1, 0) * others as f64) as u8).min(others - 1)
    }

    /// Everything that goes in `slot`, a piece to each sort that does.
    fn pieces(&self, slot: Slot) -> Vec<Piece> {
        let sorts: &[Kind] = match slot {
            Slot::MainHand => &[Kind::Sword, Kind::Axe, Kind::Mace],
            Slot::OffHand => &[Kind::Shield, Kind::Buckler],
            _ => &[Kind::Light, Kind::Medium, Kind::Heavy],
        };
        let sets: Vec<&str> = sorts.iter().map(|&kind| self.set(kind)).collect();
        Piece::all().filter(|piece| sets.contains(&piece.set().name) && piece.slots().contains(&slot)).collect()
    }
}

/// A piece of `fashion` and `level` giving `gives`, for a slot drawn first, so
/// each comes as often as another, and then of what the place has for it: in the
/// island's own cut by the chance `own` and in the common one otherwise, and in
/// any colouring.
fn found(fashion: &Fashion, level: u8, gives: Gives, own: f32, mut draw: impl FnMut() -> f32) -> Item {
    let islands = draw() < own;
    let mut pick = |of: usize| ((draw() * of as f32) as usize).min(of - 1);
    let slot = Slot::ALL[pick(Slot::ALL.len())];
    let there = fashion.pieces(slot);
    let piece = there[pick(there.len())];
    let colouring = pick(piece.set().colourings.len()) as u8;
    Item { level, gives, ..Item::of(piece, make(if islands { fashion.cut(piece) } else { 0 }, colouring)) }
}

/// Lays what each NPC that died leaves, where it stood, as a drop is laid
/// ([`Looters::lay`]). Each piece is kept for one of the players who fought it
/// ([`Fought`]), drawn evenly, so to fight beside others costs no one and a
/// crowd brings no more into play. Where nowhere there takes it, it leaves
/// nothing. The deaths are read before anything is laid: laying tells the
/// clients, on the bus the deaths came by.
pub fn leave_loot(
    mut heard: ParamSet<(MessageReader<Do>, Looters)>,
    dice: Res<Dice>,
    runtime: Res<combat::RunTime>,
    time: Res<Time>,
    islands: Res<Islands>,
    actors: Query<(&EntityType, &Loc, &Position, Option<&ActorAttributes>, Option<&Fought>)>,
) {
    let died: Vec<Entity> = heard
        .p0()
        .read()
        .filter_map(|message| match message {
            Do { event: Event::Despawn { ent, died: true } } => Some(*ent),
            _ => None,
        })
        .collect();
    let mut looters = heard.p1();
    for ent in died {
        let Ok((EntityType::Actor(actor), loc, position, attrs, fought)) = actors.get(ent) else { continue };
        let kind = actor.identity;
        let hide = skinned(kind, dice.roll(("loot", ent)).share());
        let mut left: Vec<(Lot, Option<Entity>)> = hide.into_iter().map(|stack| (stack.into(), None)).collect();
        let fighters: Vec<Entity> = fought.map_or(Vec::new(), |fought| fought.by(runtime.now(&time)).collect());
        if let (Some(attribute), Some(attrs), false) = (builds(kind), attrs, fighters.is_empty()) {
            let (finer, own) = (looters.settings.share(Setting::LootFine), looters.settings.share(Setting::LootCut));
            let level = attrs.total_level().min(u8::MAX as u32) as u8;
            let many = pieces(kind, &looters.settings, dice.roll(("equipment", ent)).share());
            let mut rolled = 0;
            let mut draw = || {
                rolled += 1;
                dice.roll(("piece", ent, rolled)).share()
            };
            // Asked only of a death that leaves something
            let fashion = (many > 0).then(|| Fashion::of(&islands, **loc)).flatten();
            for fashion in std::iter::repeat_n(fashion, many).flatten() {
                let gives = gives(attribute, finer, &mut draw);
                let item = found(&fashion, level, gives, own, &mut draw);
                let keeper = fighters[((draw() * fighters.len() as f32) as usize).min(fighters.len() - 1)];
                left.push((item.into(), Some(keeper)));
            }
        }
        for (lot, keeper) in left {
            let Some(key) = looters.lay(lot, **loc, (position.tile.q, position.tile.r), position.offset.xz(), None) else {
                info!("loot: a {} died at ({}, {}), where nothing it leaves can lie", kind.display_name(), loc.q, loc.r);
                continue;
            };
            if let Some(keeper) = keeper {
                looters.keep(key, keeper);
            }
            looters.moved(lot, Holder::World, Holder::Pile(key.0, key.1), Cause::Loot(kind));
            info!("loot: a {} left {lot:?} in slot {} of {:?}", kind.display_name(), key.1, key.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, HashSet};

    /// A dog leaves a hide on some of its deaths and nothing on the rest;
    /// the lower the roll, the likelier it leaves one.
    #[test]
    fn a_dog_leaves_a_hide_by_chance() {
        let hide = Stackable::Material(Material::Hide);
        assert_eq!(skinned(ActorIdentity::Npc(EnemyArchetype::Berserker), 0.0).map(|stack| stack.kind), Some(hide));
        assert_eq!(skinned(ActorIdentity::Npc(EnemyArchetype::Berserker), 0.999_999), None);
        let leaves = |roll: f32| skinned(ActorIdentity::Npc(EnemyArchetype::Berserker), roll).is_some();
        let rolls: Vec<f32> = (0..100).map(|i| i as f32 / 100.0).collect();
        assert!(rolls.windows(2).all(|pair| leaves(pair[0]) >= leaves(pair[1])), "a lower roll never leaves less");
    }

    /// Shares in `0..1`, one after another, the same for a `seed`.
    fn shares(seed: u64) -> impl FnMut() -> f32 {
        let (dice, mut asked) = (Dice::seeded(seed), 0);
        move || {
            asked += 1;
            dice.roll(asked).share()
        }
    }

    #[test]
    fn whatever_fights_leaves_equipment_and_a_nest_always_does() {
        let settings = Settings::default();
        for archetype in EnemyArchetype::ALL {
            assert_eq!((pieces(ActorIdentity::Npc(archetype), &settings, 0.0), pieces(ActorIdentity::Npc(archetype), &settings, 0.999)), (1, 0));
            let nest = ActorIdentity::Nest(archetype);
            assert!(pieces(nest, &settings, 0.999) > 0);
            assert_eq!(builds(nest), builds(ActorIdentity::Npc(archetype)), "a nest's is its creatures'");
        }
        assert!(Animal::ALL.into_iter().all(|animal| pieces(ActorIdentity::Animal(animal), &settings, 0.0) == 1));
        assert_eq!(pieces(ActorIdentity::Settler(default()), &settings, 0.0), 0);
    }

    /// Most pieces give nothing, each stat more is as many times as rare as the one
    /// before, and what gives any gives one of what its creature builds.
    #[test]
    fn a_better_piece_is_so_many_times_as_rare() {
        let mut draw = shares(7);
        let mut by_quality = HashMap::<u32, usize>::new();
        for _ in 0..200_000 {
            let gives = gives(Attribute::Vitality, 0.25, &mut draw);
            assert!(gives == Gives::NONE || gives.stats().any(|stat| stat.attribute() == Some(Attribute::Vitality)));
            *by_quality.entry(gives.quality()).or_default() += 1;
        }
        let of = |quality: u32| by_quality[&quality] as f32;
        assert!((0..=MOST).all(|quality| by_quality.contains_key(&quality)) && by_quality.len() == MOST as usize + 1);
        for quality in 0..MOST - 1 {
            assert!((of(quality + 1) / of(quality) - 0.25).abs() < 0.03, "{quality}: {by_quality:?}");
        }
        assert_eq!(gives(Attribute::Power, 0.0, &mut draw).quality(), 0);
        assert_eq!(gives(Attribute::Power, 1.0, &mut draw).quality(), MOST);
    }

    /// Wherever it is, something is found for every slot, in one style to a kind and
    /// every colouring: in the cut the island has for its own as often as is asked,
    /// and in the common one otherwise.
    #[test]
    fn a_place_has_something_for_every_slot() {
        for place in 0..40 {
            let fashion = Fashion { continent: (place, -place / 3), island: (2 * place, 5 - place) };
            let mut draw = shares(place as u64);
            let mut slots = HashMap::<Slot, usize>::new();
            let found: Vec<Item> = (0..4_000).map(|_| found(&fashion, 9, Gives::NONE, 0.25, &mut draw)).collect();
            for item in &found {
                *slots.entry(item.piece.slot()).or_default() += 1;
                assert!(item.level == 9 && item.piece.fits("player"));
            }
            let own: Vec<usize> = found.iter().map(|item| item.shape()).filter(|&cut| cut != 0).collect();
            assert!(own.iter().all(|&cut| cut == own[0]), "one cut is the island's");
            assert!((own.len() as f32 / found.len() as f32 - 0.25).abs() < 0.04, "{} of {}", own.len(), found.len());
            assert_eq!(found.iter().map(|item| item.colouring()).collect::<HashSet<_>>().len(), 8);
            assert!(Slot::ALL.into_iter().all(|slot| fashion.pieces(slot).iter().all(|piece| piece.slots().contains(&slot)) && slots.contains_key(&slot)), "{slots:?}");
            let sets: HashSet<&str> = found.iter().map(|item| item.piece.set().name).collect();
            assert!(sets.len() <= 8, "a style to each of three weights, three weapons and two guards: {sets:?}");
        }
    }

    /// Every cut but the common one is some island's own.
    #[test]
    fn two_islands_cut_apart() {
        let vest = Piece::named("ranger-vest");
        let cuts: HashSet<u8> = (0..60).map(|q| Fashion { continent: (0, 0), island: (q, 3 - q) }.cut(vest)).collect();
        assert_eq!(cuts, (1..vest.cuts()).collect());
    }

    #[test]
    fn two_continents_dress_apart() {
        let worn = |region: i32| [Kind::Light, Kind::Medium, Kind::Heavy, Kind::Sword].map(|kind| Fashion { continent: (region, 0), island: (0, 0) }.set(kind));
        let looks: HashSet<_> = (0..40).map(worn).collect();
        assert!(looks.len() > 30, "{} looks of 40", looks.len());
    }
}
