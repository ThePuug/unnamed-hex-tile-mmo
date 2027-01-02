use bevy::prelude::*;

use common::kit::{Kind, SETS};
use common_bevy::{
    components::{
        equipment::{make, Equipment, Inventory, Item, Piece, BAG_STACKS},
        resources::{CombatState, Endurance, Health},
        ActorAttributes, Loc,
    },
    message::{Component, Event, *},
    settings::Settings,
    tuning::Tuning,
    upgrade::salvaged,
};

use crate::systems::{characters::Character, economy::{Cause, Holder, Moved}, gathering::Spilled, settlers::provided};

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

/// Takes apart each piece a client asks to, one in its player's bag, out of a
/// fight. What was in it goes in the bag however full that is: it is never more
/// than a stack over the piece it came out of.
pub fn try_salvage(
    mut reader: MessageReader<Try>,
    mut writer: MessageWriter<Do>,
    mut moved: MessageWriter<Moved>,
    mut players: Query<(&mut Inventory, &Equipment, &Character, Option<&CombatState>)>,
) {
    for message in reader.read() {
        let Try { event: Event::Salvage { ent, item } } = message else { continue };
        let (ent, item) = (*ent, *item);
        let Ok((mut bag, worn, &Character(who), combat)) = players.get_mut(ent) else { continue };
        let Some(parts) = salvaged(item) else { continue };
        if combat.is_some_and(|combat| combat.in_combat) || !bag.take_out(worn, item) {
            continue;
        }
        moved.write(Moved::lot(item.into(), Holder::Character(who), Holder::World, Cause::Salvage));
        for part in parts {
            bag.add(part);
            moved.write(Moved::stack(part, Holder::World, Holder::Character(who), Cause::Salvage));
        }
        writer.write(Do { event: Event::Inventory { ent, bag: bag.clone() } });
    }
}

/// Betters each piece a client asks to, one its player owns, out of a fight, for
/// what that takes out of its bag. One that is worn is worn still, and what it
/// gives follows ([`gear_up`]).
pub fn try_upgrade(
    mut reader: MessageReader<Try>,
    mut writer: MessageWriter<Do>,
    mut moved: MessageWriter<Moved>,
    settings: Res<Settings>,
    mut players: Query<(&mut Inventory, &mut Equipment, &Character, &ActorAttributes, Option<&CombatState>)>,
) {
    for message in reader.read() {
        let Try { event: Event::Upgrade { ent, item, upgrade } } = message else { continue };
        let (ent, item) = (*ent, *item);
        let Ok((mut bag, mut worn, &Character(who), attrs, combat)) = players.get_mut(ent) else { continue };
        let Some((better, takes)) = upgrade.of(item, attrs.total_level(), &settings) else { continue };
        if combat.is_some_and(|combat| combat.in_combat) || !bag.contains(item) {
            continue;
        }
        let short = |bag: &Inventory| takes.iter().map(|stack| common::Stack { count: stack.count.saturating_sub(bag.count(stack.kind)), ..*stack }).filter(|stack| stack.count > 0).collect::<Vec<_>>();
        if provided(&settings) {
            for stack in short(&bag) {
                bag.add(stack);
                moved.write(Moved::stack(stack, Holder::World, Holder::Character(who), Cause::Grant));
            }
        }
        if !short(&bag).is_empty() {
            continue;
        }
        for stack in &takes {
            let spent = bag.remove(stack.kind, stack.count);
            moved.write(Moved::stack(spent, Holder::Character(who), Holder::World, Cause::Upgrade));
        }
        bag.replace(item, better);
        moved.write(Moved::lot(item.into(), Holder::Character(who), Holder::World, Cause::Upgrade));
        moved.write(Moved::lot(better.into(), Holder::World, Holder::Character(who), Cause::Upgrade));
        writer.write(Do { event: Event::Inventory { ent, bag: bag.clone() } });
        if worn.is_worn(item) {
            worn.wear(better);
            writer.write(Do { event: Event::Incremental { ent, component: Component::Equipment(*worn) } });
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

    /// A player alone with `items` in its bag, and the systems that change them;
    /// what moves is what the returned asks for.
    fn smith(items: Vec<Item>, level: u32) -> (App, Entity) {
        use common_bevy::{moment::Moment, systems::combat::resources::Fighter};
        let mut app = App::new();
        app.add_message::<Try>().add_message::<Do>().add_message::<Moved>().init_resource::<Tuning>().init_resource::<Settings>();
        app.add_systems(Update, (try_salvage, try_upgrade, gear_up).chain());
        let fighter = Fighter::new(&Tuning::DEFAULT, ActorAttributes::default().at_level(level), Moment::ZERO);
        let player = app.world_mut().spawn((fighter, Character(common::network::Identity::Key([1; 16])), Equipment::default(), Inventory { items, ..default() })).id();
        (app, player)
    }

    fn ask(app: &mut App, player: Entity, event: Event) -> (Inventory, Equipment) {
        app.world_mut().write_message(Try { event });
        app.update();
        (app.world().get::<Inventory>(player).unwrap().clone(), *app.world().get::<Equipment>(player).unwrap())
    }

    /// A piece taken apart leaves what was in it, in a bag however full; not in
    /// a fight, and never one that is worn. What goes out of play and what
    /// comes into it is told.
    #[test]
    fn a_piece_comes_apart_out_of_the_bag_and_out_of_a_fight() {
        use common_bevy::gear::{Gives, Suffix};
        let vest = Item { level: 10, gives: Gives::new(Suffix::Bear, 2), ..Item::of(Piece::named("ranger-vest"), 0) };
        let rest = vec![Item::of(Piece::named("ranger-hood"), 0); BAG_STACKS - 1];
        let (mut app, player) = smith(rest.iter().copied().chain([vest]).collect(), 10);
        let salvage = Event::Salvage { ent: player, item: vest };
        app.world_mut().get_mut::<CombatState>(player).unwrap().in_combat = true;
        assert!(ask(&mut app, player, salvage.clone()).0.contains(vest), "not in a fight");
        app.world_mut().get_mut::<CombatState>(player).unwrap().in_combat = false;
        app.world_mut().get_mut::<Equipment>(player).unwrap().wear(vest);
        assert!(ask(&mut app, player, salvage.clone()).0.contains(vest), "not off its wearer");
        app.world_mut().get_mut::<Equipment>(player).unwrap().take_off(vest);
        app.world_mut().resource_mut::<Messages<Moved>>().clear();
        let (bag, _) = ask(&mut app, player, salvage.clone());
        assert!(bag.items == rest && bag.stock == salvaged(vest).unwrap());
        assert_eq!(app.world_mut().resource_mut::<Messages<Moved>>().drain().count(), 1 + bag.stock.len());
        assert_eq!(ask(&mut app, player, salvage).0, bag, "once");
    }

    /// What a player wears is bettered where it is, for all it takes and no less,
    /// and gives its wearer the more at once.
    #[test]
    fn a_worn_piece_is_bettered_where_it_is() {
        use common_bevy::{gear::{Gives, Stat, Suffix}, upgrade::Upgrade};
        let vest = Item { level: 8, gives: Gives::new(Suffix::Bear, 1), ..Item::of(Piece::named("ranger-vest"), 0) };
        let (mut app, player) = smith(vec![vest], 10);
        app.world_mut().get_mut::<Equipment>(player).unwrap().wear(vest);
        app.update();
        let given = |app: &App| app.world().get::<ActorAttributes>(player).unwrap().gear().pieces(Stat::Constitution);
        let before = given(&app);
        let (better, takes) = Upgrade::Level.of(vest, 10, &Settings::default()).unwrap();
        let raise = Event::Upgrade { ent: player, item: vest, upgrade: Upgrade::Level };
        for stack in &takes {
            let (bag, _) = ask(&mut app, player, raise.clone());
            assert!(bag.contains(vest), "with {:?}", bag.stock);
            app.world_mut().get_mut::<Inventory>(player).unwrap().add(*stack);
        }
        let (bag, worn) = ask(&mut app, player, raise);
        assert!(bag.items == [better] && bag.stock.is_empty() && worn.is_worn(better) && worn.items().count() == 1);
        assert!(given(&app) > before);
        app.world_mut().resource_mut::<Settings>().set(common_bevy::settings::Setting::FreeMaterials, 1);
        let (bag, _) = ask(&mut app, player, Event::Upgrade { ent: player, item: better, upgrade: Upgrade::Stat });
        assert!(bag.items[0].gives.quality() == 2 && bag.stock.is_empty(), "provided, it takes nothing of the player's");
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
