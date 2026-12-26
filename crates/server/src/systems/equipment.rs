use bevy::prelude::*;

use common::kit::{Kind, SETS};
use common_bevy::{
    components::{equipment::{Equipment, Inventory, Item, Piece, BAG_STACKS}, Loc},
    message::{Component, Event, *},
};

use crate::systems::{economy::{Cause, Holder}, gathering::Spilled};

/// Wears or takes off the item a client asked about, when the player owns
/// it, and tells every client that sees the actor. Wearing moves the item
/// out of the bag and what held its slots in; taking it off moves it into
/// the bag, and waits for a free stack.
pub fn try_wear(
    mut reader: MessageReader<Try>,
    mut writer: MessageWriter<Do>,
    mut query: Query<(&Inventory, &mut Equipment)>,
) {
    for message in reader.read() {
        let Try { event: Event::Wear { ent, item, on } } = message else { continue };
        let (ent, item, on) = (*ent, *item, *on);
        let Ok((bag, mut equipment)) = query.get_mut(ent) else { continue };
        if !bag.contains(item) {
            continue;
        }
        let changed = if on {
            let was = equipment.is_worn(item);
            equipment.wear(item);
            !was
        } else {
            equipment.is_worn(item) && bag.stacks(&equipment) < BAG_STACKS && equipment.take_off(item)
        };
        if changed {
            writer.write(Do { event: Event::Incremental { ent, component: Component::Equipment(*equipment) }});
        }
    }
}

/// Lays an outfit about each actor an admin asks one for, drawn at random:
/// its pieces lie as any drop does ([`Spilled`]), anyone's to take.
pub fn try_spawn_outfit(mut reader: MessageReader<Try>, mut spilled: MessageWriter<Spilled>, actors: Query<&Loc>) {
    for message in reader.read() {
        let Try { event: Event::SpawnOutfit { ent } } = message else { continue };
        let Ok(loc) = actors.get(*ent) else { continue };
        let held = outfit([rand::random(), rand::random(), rand::random()], rand::random()).map(|item| (item.into(), Holder::World)).collect();
        spilled.write(Spilled { at: **loc, held, cause: Cause::Grant });
    }
}

/// Every piece of one set of armour, a weapon and what is parried with, the
/// sets each of `picks` falls on counting round those of its sort, each made
/// in `seed`, so the armour matches.
fn outfit(picks: [u32; 3], seed: u8) -> impl Iterator<Item = Item> {
    let sorts: [fn(Kind) -> bool; 3] = [Kind::is_armour, Kind::is_weapon, Kind::is_guard];
    let drawn: Vec<&str> = sorts.into_iter().zip(picks).map(|(sort, pick)| {
        let sets: Vec<_> = SETS.iter().filter(|set| sort(set.kind)).collect();
        sets[pick as usize % sets.len()].name
    }).collect();
    Piece::all().filter(move |piece| drawn.contains(&piece.set().name)).map(move |piece| Item::of(piece, seed))
}

#[cfg(test)]
mod tests {
    use super::*;
    use common_bevy::components::equipment::Slot;

    /// Whichever sets are drawn, their pieces go on together, one displacing
    /// no other, dress the whole body, both hands with it, and the armour is
    /// of one make.
    #[test]
    fn an_outfit_is_worn_whole_and_matches() {
        for pick in 0..SETS.len() as u32 {
            let mut worn = Equipment::default();
            for item in outfit([pick; 3], 0x21) {
                assert_eq!(worn.wear(item), vec![], "{}", item.piece.name());
            }
            assert!(Slot::ALL.into_iter().all(|slot| worn.worn(slot).is_some()));
            let armour = worn.items().filter(|item| item.piece.set().kind.is_armour());
            let makes: std::collections::HashSet<_> = armour.map(|item| (item.piece.set().name, item.seed)).collect();
            assert_eq!(makes.len(), 1);
        }
    }
}
