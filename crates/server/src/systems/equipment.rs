use bevy::prelude::*;

use common::kit::{Kind, SETS};
use common_bevy::{
    components::{
        equipment::{make, Equipment, Inventory, Item, Piece, BAG_STACKS},
        resources::{CombatState, Endurance, Health},
        ActorAttributes, Loc,
    },
    message::{Component, Event, *},
    tuning::Tuning,
};

use crate::systems::{characters::Character, economy::{Cause, Holder}, gathering::Spilled};

/// Wears or takes off the item a client asked about, when the player owns
/// it and is in no fight, and tells every client that sees the actor. Wearing
/// moves the item out of the bag and what held its slots in; taking it off
/// moves it into the bag, and waits for a free stack. What it gives its wearer
/// follows ([`gear_up`]).
pub fn try_wear(
    mut reader: MessageReader<Try>,
    mut writer: MessageWriter<Do>,
    mut query: Query<(&Inventory, &mut Equipment, Option<&CombatState>)>,
) {
    for message in reader.read() {
        let Try { event: Event::Wear { ent, item, on } } = message else { continue };
        let (ent, item, on) = (*ent, *item, *on);
        let Ok((bag, mut equipment, combat)) = query.get_mut(ent) else { continue };
        if !bag.contains(item) || combat.is_some_and(|combat| combat.in_combat) {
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

/// A build's pools, which go with it: health and endurance are resized with
/// what sets them, each as full as it was, so nothing worn and no respec heals
/// or wounds.
#[derive(bevy::ecs::query::QueryData)]
#[query_data(mutable)]
pub struct Held {
    ent: Entity,
    pub attrs: &'static mut ActorAttributes,
    health: &'static mut Health,
    endurance: Option<&'static mut Endurance>,
}

impl HeldItem<'_, '_> {
    /// Resizes them to the attributes as they stand, and tells every client
    /// that sees the actor.
    pub fn settle(&mut self, tuning: &Tuning, writer: &mut MessageWriter<Do>) {
        let ent = self.ent;
        self.health.resize(self.attrs.max_health(tuning));
        writer.write(Do { event: Event::Incremental { ent, component: Component::Health(*self.health) } });
        if let Some(endurance) = self.endurance.as_mut() {
            endurance.resize(self.attrs.max_endurance(tuning));
            writer.write(Do { event: Event::Incremental { ent, component: Component::Endurance(**endurance) } });
        }
    }
}

/// Has what each player wears give it what it gives one of its level, as either
/// changes.
pub fn gear_up(tuning: Res<Tuning>, mut writer: MessageWriter<Do>, mut players: Query<(&Equipment, Held), (With<Character>, Or<(Changed<Equipment>, Changed<ActorAttributes>)>)>) {
    for (worn, mut held) in &mut players {
        let geared = held.attrs.geared(&tuning, Some(worn));
        if geared.gear() == held.attrs.gear() {
            continue;
        }
        *held.attrs = geared;
        writer.write(Do { event: Event::Incremental { ent: held.ent, component: Component::Attributes(geared) } });
        held.settle(&tuning, &mut writer);
    }
}

/// Lays an outfit about each actor an admin asks one for, drawn at random:
/// its pieces lie as any drop does ([`Spilled`]), anyone's to take.
pub fn try_spawn_outfit(mut reader: MessageReader<Try>, mut spilled: MessageWriter<Spilled>, actors: Query<&Loc>) {
    for message in reader.read() {
        let Try { event: Event::SpawnOutfit { ent } } = message else { continue };
        let Ok(loc) = actors.get(*ent) else { continue };
        let held = outfit([rand::random(), rand::random(), rand::random()], make(rand::random(), rand::random())).map(|item| (item.into(), Holder::World)).collect();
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

    /// What a player puts on gives it at once what it gives one of its level,
    /// its pools as full as they were; and in a fight nothing goes on or off.
    #[test]
    fn what_is_worn_gives_and_no_one_changes_in_a_fight() {
        use common_bevy::{components::loadout::Loadout, gear::{Gives, Suffix}, moment::Moment, systems::combat::resources::Fighter};
        let tuning = Tuning::DEFAULT;
        let vest = Item { level: 10, gives: Gives::new(Suffix::Bear, 2), ..Item::of(Piece::named("ranger-vest"), 0) };
        let mut app = App::new();
        app.add_message::<Try>().add_message::<Do>().init_resource::<Tuning>().add_systems(Update, (try_wear, gear_up).chain());
        let fighter = Fighter::new(&tuning, ActorAttributes::default().at_level(10), Moment::ZERO);
        let player = app.world_mut().spawn((fighter, Character(common::network::Identity::Key([1; 16])), Equipment::default(), Inventory { items: vec![vest], ..default() }, Loadout::DEFAULT)).id();
        app.world_mut().get_mut::<Health>(player).unwrap().state /= 2.0;
        let wear = |app: &mut App, on: bool| {
            app.world_mut().write_message(Try { event: Event::Wear { ent: player, item: vest, on } });
            app.update();
            let (health, attrs) = (*app.world().get::<Health>(player).unwrap(), *app.world().get::<ActorAttributes>(player).unwrap());
            (health.max, health.state / health.max, attrs.force(&tuning))
        };
        let bare = (tuning.base_health, 0.5, 1.0);
        let worn = wear(&mut app, true);
        assert!(worn.0 > bare.0 && worn.1 == bare.1 && worn.2 > bare.2, "{worn:?}");
        app.world_mut().get_mut::<CombatState>(player).unwrap().in_combat = true;
        assert_eq!(wear(&mut app, false), worn, "not in a fight");
        app.world_mut().get_mut::<CombatState>(player).unwrap().in_combat = false;
        assert_eq!(wear(&mut app, false), bare);
    }

    /// A bar filled by what a piece adds to its wearer's Repertoire keeps its
    /// skills as the piece comes off, and the last is carried again with it on.
    #[test]
    fn a_bar_keeps_its_skills_as_what_carried_them_comes_off() {
        use common_bevy::{components::loadout::Loadout, gear::{Gives, Suffix}, message::AbilityType, moment::Moment, systems::combat::resources::Fighter};
        let tuning = Tuning { gear_repertoire: 3.0, ..Tuning::DEFAULT };
        let hood = Item { level: 10, gives: Gives::new(Suffix::Raven, 1), ..Item::of(Piece::named("ranger-hood"), 0) };
        let full = Loadout::DEFAULT.placed(AbilityType::Kick, 7);
        let mut app = App::new();
        app.add_message::<Try>().add_message::<Do>().insert_resource(tuning).add_systems(Update, (try_wear, gear_up).chain());
        let fighter = Fighter::new(&tuning, ActorAttributes::default().at_level(10), Moment::ZERO);
        let player = app.world_mut().spawn((fighter, Character(common::network::Identity::Key([1; 16])), Equipment::default(), Inventory { items: vec![hood], ..default() }, full)).id();
        let wear = |app: &mut App, on: bool| {
            app.world_mut().write_message(Try { event: Event::Wear { ent: player, item: hood, on } });
            app.update();
            let (bar, attrs) = (*app.world().get::<Loadout>(player).unwrap(), *app.world().get::<ActorAttributes>(player).unwrap());
            (bar, bar.skills().map(|skill| bar.carries(skill, &tuning, &attrs)).collect::<Vec<_>>())
        };
        let (bar, carried) = wear(&mut app, true);
        assert!(bar == full && carried.iter().all(|&carried| carried));
        let (bar, without) = wear(&mut app, false);
        assert!(bar == full && without.iter().rposition(|&carried| !carried) == Some(5) && without[..5] == carried[..5], "{without:?}");
        assert_eq!(wear(&mut app, true), (full, carried));
    }

    /// Whichever sets are drawn, their pieces go on together, one displacing
    /// no other, dress the whole body, both hands with it, and the armour is
    /// of one make.
    #[test]
    fn an_outfit_is_worn_whole_and_matches() {
        for pick in 0..SETS.len() as u32 {
            let mut worn = Equipment::default();
            for item in outfit([pick; 3], make(2, 1)) {
                assert_eq!(worn.wear(item), vec![], "{}", item.piece.name());
            }
            assert!(Slot::ALL.into_iter().all(|slot| worn.worn(slot).is_some()));
            let armour = worn.items().filter(|item| item.piece.set().kind.is_armour());
            let makes: std::collections::HashSet<_> = armour.map(|item| (item.piece.set().name, item.seed)).collect();
            assert_eq!(makes.len(), 1);
        }
    }
}
