//! The character panel's equipment tab: what the player wears, in its slots round
//! the closeup, and under that every piece it has to wear. A digit looks at a piece
//! (`inspect`), which takes the closeup's place, and Enter there puts it on or
//! takes it off. Two more keys better it ([`BETTERS`]), worn or not.

use bevy::prelude::*;

use common_bevy::{
    components::{
        equipment::{Equipment, Inventory, Item, Lot, Slot},
        resources::CombatState,
        Actor, ActorAttributes,
    },
    message::{Event, Try},
    settings::{Setting, Settings},
    tuning::Tuning,
    upgrade::Upgrade,
};

use crate::{
    plugins::{lettering::CREAM, stone::{stage, Stone}},
    systems::{
        cell::{self, cell, list, next_row, place, List, Marks, Pick, KEYCODE_ROW},
        character_panel::{CharacterPanelState, PanelTab, TabContent},
        focus::Panel,
        gathering::ENTRY_KEYS,
        inspect::{pane, Acts, Does, Looked, Offer},
        keycap::Cap,
    },
};

/// The key to each way a piece is bettered, and what it does.
const BETTERS: [(Upgrade, KeyCode, Cap, &str); 2] = [
    (Upgrade::Level, KeyCode::NumpadMultiply, crate::cap!(KeyCode::NumpadMultiply), "Raise the piece looked at a level, out of combat"),
    (Upgrade::Stat, KeyCode::NumpadDivide, crate::cap!(KeyCode::NumpadDivide), "Add the next stat of its suffix to the piece looked at, out of combat"),
];

/// Where the closeup is drawn.
#[derive(Component)]
pub struct CloseupView;

/// What the tab shows over its list: the player in what it wears, or the piece
/// looked at.
#[derive(Component)]
pub struct Shows;

/// The square of one of the body's slots.
#[derive(Component)]
pub struct Square(Slot);

/// The player in what it wears, and what is under it, laid out again as it changes.
#[derive(Component)]
pub struct Dressed;
#[derive(Component)]
pub struct Wearables;

/// Side of a slot's square, and the room between two: six stand as tall as the
/// closeup, in px.
const SLOT: f32 = 58.0;
const SLOT_GAP: f32 = 6.0;
const TALL: f32 = 6.0 * SLOT + 5.0 * SLOT_GAP;

/// Spawns the tab's content under `content`, hidden until the tab is chosen.
pub fn spawn_tab(commands: &mut Commands, content: Entity) {
    let column = || Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(SLOT_GAP), ..default() };
    commands
        .spawn((TabContent(PanelTab::Equipment), Node { display: Display::None, flex_direction: FlexDirection::Column, row_gap: Val::Px(14.), ..default() }, ChildOf(content)))
        .with_children(|tab| {
            tab.spawn((Shows, Node { height: Val::Px(TALL), ..default() })).with_children(|shows| {
                shows.spawn((Dressed, Node { width: Val::Percent(100.), column_gap: Val::Px(14.), ..default() })).with_children(|row| {
                    // The body's six slots, squares stacked down the closeup's left
                    row.spawn(column()).with_children(|slots| {
                        for slot in Slot::BODY {
                            square(slots, slot);
                        }
                    });
                    row.spawn(stage(Node { height: Val::Px(TALL), flex_grow: 1.0, justify_content: JustifyContent::Center, ..default() }))
                        .with_child((CloseupView, Node { height: Val::Percent(100.), aspect_ratio: Some(7.0 / 9.0), ..default() }));
                    // Down its right, five held for accessories, which are unbuilt, and
                    // under them the main hand, which holds a weapon, and the off hand,
                    // which holds a shield
                    row.spawn(column()).with_children(|slots| {
                        for _ in 0..Slot::BODY.len() - 1 {
                            slots.spawn((Node { width: Val::Px(SLOT), height: Val::Px(SLOT), ..default() }, Stone::Well));
                        }
                        slots.spawn(Node { column_gap: Val::Px(SLOT_GAP), ..default() }).with_children(|hands| {
                            square(hands, Slot::MainHand);
                            square(hands, Slot::OffHand);
                        });
                    });
                });
            });
            tab.spawn((Wearables, Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(12.), ..default() }));
        });
}

/// The square of `slot` under `parent`, filled by `update`.
fn square(parent: &mut ChildSpawnerCommands, slot: Slot) {
    parent.spawn((Square(slot), Node { width: Val::Px(SLOT), height: Val::Px(SLOT), flex_shrink: 0., ..default() }));
}

/// `0` steps back, from what is looked at and then out of the panel, and `-` and
/// `+` move between tabs; while the equipment tab shows, the digits look at a piece
/// of its list and Enter wears the one looked at, or takes it off. The other tabs
/// read their own keys.
pub fn handle_numpad(
    mut keys: crate::systems::help::Keys,
    mut state: ResMut<CharacterPanelState>,
    player: Query<(Entity, &Inventory, &Equipment, Option<&CombatState>), With<Actor>>,
    mut writer: MessageWriter<Try>,
) {
    let mut keys = keys.of(Panel::Character);
    if keys.back("Step back, and out of the character panel") {
        if !state.lets_go() {
            state.close();
        }
        return;
    }
    if keys.pressed(KeyCode::NumpadSubtract, "Show the tab above") {
        let above = state.tab.above();
        state.show(above);
    }
    if keys.pressed(KeyCode::NumpadAdd, "Show the tab below") {
        let below = state.tab.below();
        state.show(below);
    }
    if state.tab != PanelTab::Equipment {
        return;
    }
    let Ok((ent, bag, equipment, combat)) = player.single() else { return };
    if keys.pressed(KEYCODE_ROW, "Go down a row of the wearables") {
        state.row = next_row(state.row, bag.items.len());
    }
    for (column, key) in ENTRY_KEYS.iter().enumerate() {
        if keys.pressed(*key, "Look at the piece in this column") {
            state.looked = bag.items.get(place(state.row, column)).map(|&item| Pick::Piece(item));
        }
    }
    if let Some(Pick::Piece(item)) = state.looked {
        // Nothing goes on or off in a fight
        if keys.pressed(KeyCode::NumpadEnter, "Wear the piece looked at, or take it off, out of combat") && !combat.is_some_and(|combat| combat.in_combat) {
            writer.write(Try { event: Event::Wear { ent, item, on: !equipment.is_worn(item) } });
            state.looked = None;
            return;
        }
        for (upgrade, key, _, does) in BETTERS {
            if keys.pressed(key, does) {
                writer.write(Try { event: Event::Upgrade { ent, item, upgrade } });
            }
        }
    }
}

/// What may be made of `item` by one of `level`, and what each would take of its
/// `bag`.
fn offers(item: Item, bag: &Inventory, level: u32, fights: bool, settings: &Settings) -> Vec<Offer> {
    let provided = settings.get(Setting::FreeMaterials) != 0;
    let offer = |(upgrade, _, key, _): (Upgrade, KeyCode, Cap, &str)| {
        let (better, takes) = upgrade.of(item, level, settings)?;
        let says = match upgrade {
            Upgrade::Level => format!("level {}", better.level),
            Upgrade::Stat => format!("+ {}", better.gives.stats().last()?.name()),
        };
        let stacks: Vec<_> = takes.into_iter().map(|stack| (stack, provided || bag.count(stack.kind) >= stack.count)).collect();
        Some(Offer { key, says, acts: !fights && stacks.iter().all(|&(_, enough)| enough), gives: false, stacks })
    };
    BETTERS.into_iter().filter_map(offer).collect()
}

/// What the tab last laid out: its list, what is worn, and with a piece looked at
/// whether the player fights, its level and what may be made of the piece.
type Shown = (List, Equipment, Option<(Item, bool, u32, Vec<Offer>)>);

/// While the tab shows, lays it out again whenever what the player has, wears or
/// looks at changes.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn update(
    mut commands: Commands,
    assets: Res<AssetServer>,
    (tuning, settings): (Res<Tuning>, Res<Settings>),
    mut state: ResMut<CharacterPanelState>,
    player: Query<(&Inventory, &Equipment, Option<&CombatState>, Option<&ActorAttributes>), With<Actor>>,
    wearables: Single<Entity, With<Wearables>>,
    shows: Single<Entity, With<Shows>>,
    mut dressed: Single<&mut Node, With<Dressed>>,
    squares: Query<(Entity, &Square)>,
    mut looking: Local<Option<Entity>>,
    mut shown: Local<Option<Shown>>,
) {
    if !state.visible || state.tab != PanelTab::Equipment {
        return;
    }
    let Ok((bag, worn, combat, attrs)) = player.single() else { return };
    let lots: Vec<(Lot, bool)> = bag.items.iter().map(|&item| (Lot::Piece(item), worn.is_worn(item))).collect();
    let level = attrs.map_or(1, |attrs| attrs.total_level());
    let was = state.looked.and_then(|pick| match pick {
        Pick::Piece(item) => Some(item),
        Pick::Stack(_) => None,
    });
    // One just bettered is looked at still
    let item = was.and_then(|was| {
        let now = Upgrade::ALL.into_iter().filter_map(|upgrade| Some(upgrade.of(was, level, &settings)?.0));
        std::iter::once(was).chain(now).find(|&item| bag.contains(item))
    });
    let looked = item.map(Pick::Piece);
    if state.looked != looked {
        state.looked = looked;
    }
    let row = cell::within(state.row, lots.len());
    if row != state.row {
        state.row = row;
    }
    let fights = combat.is_some_and(|combat| combat.in_combat);
    let looked = item.map(|item| (item, fights, level, offers(item, bag, level, fights, &settings)));
    let now = (List { title: "Wearables", lots, row, looked: state.looked }, *worn, looked);
    if shown.as_ref() == Some(&now) {
        return;
    }
    if shown.as_ref().is_none_or(|shown| shown.1 != now.1) {
        for (square, &Square(slot)) in &squares {
            commands.entity(square).despawn_related::<Children>().with_children(|square| {
                let held = worn.worn(slot);
                let mut drawn = cell(square, &assets, SLOT, held.map(Lot::Piece), Marks::default());
                if held.is_none() {
                    drawn.insert(Node { width: Val::Px(SLOT), height: Val::Px(SLOT), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() });
                    drawn.with_child((Text::new(slot.name()), TextFont { font_size: FontSize::Px(14.), ..default() }, TextColor(CREAM), TextLayout::justify(Justify::Center)));
                }
            });
        }
    }
    commands.entity(*wearables).despawn_related::<Children>().with_children(|parent| list(parent, &assets, &now.0));
    if let Some(pane) = looking.take() {
        commands.entity(pane).despawn();
    }
    dressed.display = if now.2.is_some() { Display::None } else { Display::Flex };
    if let Some((item, fights, level, offers)) = &now.2 {
        let item = *item;
        commands.entity(*shows).with_children(|shows| {
            let does = Does::Enter(if worn.is_worn(item) { "take off" } else { "wear" }, !*fights);
            *looking = Some(pane(shows, &assets, &tuning, &Looked { lot: Lot::Piece(item), worn, level: *level }, Acts { does, offers, back: "back" }, TALL));
        });
    }
    *shown = Some(now);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_stop_at_the_strip_ends() {
        assert_eq!(PanelTab::Attributes.above(), PanelTab::Attributes);
        assert_eq!(PanelTab::Attributes.below(), PanelTab::Skills);
        assert_eq!(PanelTab::Skills.below(), PanelTab::Equipment);
        assert_eq!(PanelTab::Equipment.below(), PanelTab::Mounts);
        assert_eq!(PanelTab::Bag.below(), PanelTab::Bag);
        assert_eq!(PanelTab::Bag.above(), PanelTab::Mounts);
        assert_eq!(PanelTab::Equipment.above(), PanelTab::Skills);
        assert_eq!(PanelTab::Skills.above(), PanelTab::Attributes);
        assert_eq!(PanelTab::ALL.first().copied(), Some(PanelTab::default()));
    }

    /// Each way there is to better a piece is offered with what it takes, and would be
    /// done only out of a fight and with all of that in the bag.
    #[test]
    fn a_piece_is_offered_bettered_for_what_the_bag_holds() {
        use common_bevy::{components::equipment::Piece, gear::{Gives, Suffix}};
        let settings = Settings::default();
        let vest = Item { level: 4, gives: Gives::new(Suffix::Bear, 1), ..Item::of(Piece::named("ranger-vest"), 0) };
        let mut bag = Inventory { items: vec![vest], ..default() };
        let acts = |bag: &Inventory, fights: bool| offers(vest, bag, 5, fights, &settings).iter().map(|offer| offer.acts).collect::<Vec<_>>();
        assert_eq!(acts(&bag, false), [false, false]);
        Upgrade::Level.of(vest, 5, &settings).unwrap().1.into_iter().for_each(|stack| bag.add(stack));
        assert_eq!(acts(&bag, false), [true, false], "a stat costs more");
        assert_eq!(acts(&bag, true), [false, false]);
        assert!(offers(Item { gives: Gives::NONE, ..vest }, &bag, 5, false, &settings).is_empty());
    }

    /// 0 lets go of what is looked at first, and with nothing held it leaves the
    /// panel.
    #[test]
    fn stepping_back_lets_go_of_what_is_held_first() {
        let mut state = CharacterPanelState { visible: true, tab: PanelTab::Bag, looked: Some(Pick::Stack(common::Stackable::Material(common::Material::Softwood))), ..default() };
        assert!(state.lets_go());
        assert_eq!(state.looked, None);
        assert!(!state.lets_go());
    }
}
