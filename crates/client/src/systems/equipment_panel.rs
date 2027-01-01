//! The character panel's equipment tab: the six slots down the left of the
//! closeup and the bag below in rows of nine, worked from the numpad.

use bevy::prelude::*;

use common_bevy::{
    components::{
        equipment::{Equipment, Inventory, Item, Lot, Slot},
        resources::CombatState,
        Actor,
    },
    message::{Event, Try},
};

use crate::{
    systems::character_panel::{close, CharacterPanel, CharacterPanelState, PanelTab, TabContent},
};

/// Items to a bag row: one per digit key.
pub const BAG_WIDTH: usize = 9;

/// Where the closeup is drawn.
#[derive(Component)]
pub struct CloseupView;

/// The text naming an empty slot.
#[derive(Component)]
pub struct SlotText(pub Slot);

/// The icon of what a slot holds, and the item it shows.
#[derive(Component)]
pub struct SlotIcon {
    pub slot: Slot,
    shown: Option<Item>,
}

/// The icon an item is shown by: the piece alone in the item's cut,
/// painted in its colouring (`plugins::icon`).
pub(crate) fn icon(asset_server: &AssetServer, item: Item) -> Handle<Image> {
    asset_server.load(crate::plugins::icon::path(item))
}

/// How good each piece is, by how many stats it gives: what is round its icon
/// wherever it is shown. The colours players know from other games, plain first.
const QUALITIES: [Color; 6] = [
    UNWORN, Color::srgb(0.78, 0.78, 0.78), Color::srgb(0.30, 0.80, 0.30), Color::srgb(0.25, 0.52, 1.0), Color::srgb(0.68, 0.35, 0.95), Color::srgb(1.0, 0.55, 0.10),
];

/// The colour of how good `item` is.
pub(crate) fn quality(item: Item) -> Color {
    QUALITIES[(item.gives.quality() as usize).min(QUALITIES.len() - 1)]
}

/// The line round a cell that holds `lot`: of a piece its quality.
pub(crate) fn edge(lot: Option<Lot>) -> Color {
    match lot {
        Some(Lot::Piece(item)) => quality(item),
        _ => UNWORN,
    }
}

/// Names each stat `item` gives, one under another, small enough that the longest
/// is no wider than its cell. Every piece of a level gives as much of each, so its
/// level and these say all of it.
pub(crate) fn gives(parent: &mut ChildSpawnerCommands, item: Item) {
    for stat in item.gives.stats() {
        parent.spawn((Text::new(stat.name()), TextFont { font_size: FontSize::Px(9.0), ..default() }, TextColor(quality(item)), TextLayout::no_wrap()));
    }
}

/// The bag's rows of cells.
#[derive(Component)]
pub struct BagGrid;

/// What the piece of a bag cell gives, under it, shown on the cursor's row.
#[derive(Component)]
pub struct BagCellGives(usize);

/// One bag cell, by the item's index in the bag.
#[derive(Component)]
pub struct BagCell(pub usize);

/// A cell's digit key hint, shown on the cursor's row.
#[derive(Component)]
pub struct BagCellKey;

pub(crate) const CELL: f32 = 64.0;
/// A slot square: six of them stand as tall as the closeup.
const SLOT: f32 = 56.0;
/// What is behind a piece that is worn.
const WORN: Color = Color::srgba(0.42, 0.31, 0.06, 0.95);
pub(crate) const UNWORN: Color = Color::srgb(0.35, 0.35, 0.35);
pub(crate) const CURSOR_ROW: Color = Color::srgba(0.25, 0.25, 0.25, 0.9);
pub(crate) const OTHER_ROW: Color = Color::srgba(0.15, 0.15, 0.15, 0.8);

/// Spawns the tab's content under `content`, hidden until the tab is chosen.
pub fn spawn_tab(commands: &mut Commands, content: Entity) {
    commands
        .spawn((
            TabContent(PanelTab::Equipment),
            Node {
                display: Display::None,
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(12.),
                ..default()
            },
            ChildOf(content),
        ))
        .with_children(|tab| {
            tab.spawn(Node {
                flex_direction: FlexDirection::Row,
                column_gap: Val::Px(16.),
                ..default()
            })
            .with_children(|row| {
                // The body's six slots, squares stacked down the closeup's left.
                row.spawn(Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(4.),
                    ..default()
                })
                .with_children(|slots| {
                    for slot in Slot::BODY {
                        slot_square(slots, slot);
                    }
                });

                row.spawn((
                    CloseupView,
                    Node {
                        width: Val::Px(280.),
                        height: Val::Px(360.),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        border: UiRect::all(Val::Px(1.)),
                        border_radius: BorderRadius::all(Val::Px(4.)),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.05, 0.05, 0.05, 0.9)),
                    BorderColor::all(UNWORN),
                ));

                // Down the closeup's right, five squares held for accessories,
                // which are unbuilt, and under them the main hand, which holds
                // a weapon, and the off hand, which holds a shield.
                row.spawn(Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(4.),
                    ..default()
                })
                .with_children(|slots| {
                    for _ in 0..Slot::BODY.len() - 1 {
                        slots.spawn(held_square());
                    }
                    slots
                        .spawn(Node {
                            flex_direction: FlexDirection::Row,
                            column_gap: Val::Px(4.),
                            ..default()
                        })
                        .with_children(|hands| {
                            slot_square(hands, Slot::MainHand);
                            slot_square(hands, Slot::OffHand);
                        });
                });
            });

            tab.spawn(Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.),
                ..default()
            })
            .with_children(|bag| {
                use crate::systems::keycap::{hint_row, Hint};
                hint_row(bag, Some("Wearables"), &[Hint::range(&crate::caps!(crate::systems::gathering::ENTRY_KEYS), "wear or take off"), Hint::key(crate::cap!(KeyCode::NumpadDecimal), "next row")]);
                bag.spawn((
                    BagGrid,
                    Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(4.),
                        ..default()
                    },
                ));
            });
        });
}

/// A slot's square under `parent`: its item's icon, or the slot's name while
/// it is empty.
fn slot_square(parent: &mut ChildSpawnerCommands, slot: Slot) {
    parent
        .spawn((
            Node {
                width: Val::Px(SLOT),
                height: Val::Px(SLOT),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                border: UiRect::all(Val::Px(2.)),
                border_radius: BorderRadius::all(Val::Px(4.)),
                ..default()
            },
            BackgroundColor(OTHER_ROW),
            BorderColor::all(UNWORN),
        ))
        .with_children(|cell| {
            // Placed absolutely so that, hidden, it leaves the name centred
            // rather than pushed aside.
            cell.spawn((
                SlotIcon { slot, shown: None },
                ImageNode::default(),
                Node {
                    position_type: PositionType::Absolute,
                    width: Val::Px(SLOT - 8.0),
                    height: Val::Px(SLOT - 8.0),
                    ..default()
                },
                Visibility::Hidden,
            ));
            cell.spawn((
                SlotText(slot),
                Text::new(slot.name()),
                TextFont { font_size: FontSize::Px(11.0), ..default() },
                TextColor(Color::srgb(0.6, 0.6, 0.6)),
                TextLayout::justify(Justify::Center),
            ));
        });
}

/// A square held for a slot that is not built yet.
fn held_square() -> (Node, BackgroundColor, BorderColor) {
    (
        Node {
            width: Val::Px(SLOT),
            height: Val::Px(SLOT),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            border: UiRect::all(Val::Px(2.)),
            border_radius: BorderRadius::all(Val::Px(4.)),
            ..default()
        },
        BackgroundColor(OTHER_ROW),
        BorderColor::all(Color::srgb(0.25, 0.25, 0.25)),
    )
}

/// `0` closes the panel and `-` and `+` move between tabs; while the
/// equipment tab shows, the digits act on its bag. The other tabs read their
/// own keys.
pub fn handle_numpad(
    mut keys: crate::systems::help::Keys,
    mut state: ResMut<CharacterPanelState>,
    mut panel: Query<&mut Visibility, With<CharacterPanel>>,
    player: Query<(Entity, &Inventory, &Equipment), With<Actor>>,
    mut writer: MessageWriter<Try>,
) {
    let mut keys = keys.of(crate::systems::focus::Panel::Character);
    if keys.back("Close the character panel") {
        if let Ok(mut visibility) = panel.single_mut() {
            close(&mut state, &mut visibility);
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
    let Ok((ent, bag, equipment)) = player.single() else { return };
    if keys.pressed(KeyCode::NumpadDecimal, "Show the wearables' next row") {
        state.bag_row = (state.bag_row + 1) % rows(bag.items.len());
    }
    for (column, key) in crate::systems::gathering::ENTRY_KEYS.iter().enumerate() {
        if !keys.pressed(*key, "Wear or take off the piece in this column") {
            continue;
        }
        let Some(&item) = bag.items.get(state.bag_row * BAG_WIDTH + column) else { continue };
        writer.write(Try { event: Event::Wear { ent, item, on: !equipment.is_worn(item) } });
    }
}

/// The bag's row count, never less than one so the cursor has a row.
fn rows(items: usize) -> usize {
    items.div_ceil(BAG_WIDTH).max(1)
}

/// Lays the bag out again whenever its contents change.
pub fn rebuild_bag(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    player: Query<&Inventory, (With<Actor>, Changed<Inventory>)>,
    grid: Query<Entity, With<BagGrid>>,
) {
    let (Ok(bag), Ok(grid)) = (player.single(), grid.single()) else { return };
    commands.entity(grid).despawn_related::<Children>();
    for (r, row) in bag.items.chunks(BAG_WIDTH).enumerate() {
        commands
            .spawn((
                Node { flex_direction: FlexDirection::Row, column_gap: Val::Px(4.), ..default() },
                ChildOf(grid),
            ))
            .with_children(|cells| {
                for (c, &item) in row.iter().enumerate() {
                    let at = r * BAG_WIDTH + c;
                    cells
                        .spawn(Node { flex_direction: FlexDirection::Column, width: Val::Px(CELL), row_gap: Val::Px(2.), ..default() })
                        .with_children(|column| {
                            column
                                .spawn((
                                    BagCell(at),
                                    Node {
                                        width: Val::Px(CELL),
                                        height: Val::Px(CELL),
                                        justify_content: JustifyContent::Center,
                                        align_items: AlignItems::Center,
                                        border: UiRect::all(Val::Px(2.)),
                                        border_radius: BorderRadius::all(Val::Px(4.)),
                                        ..default()
                                    },
                                    BackgroundColor(OTHER_ROW),
                                    BorderColor::all(quality(item)),
                                ))
                                .with_children(|cell| {
                                    crate::systems::bag_panel::cell_contents(cell, &asset_server, Lot::Piece(item), 1.0);
                                    crate::systems::keycap::corner_keycap(cell, crate::caps!(crate::systems::gathering::ENTRY_KEYS)[c]).insert((BagCellKey, Visibility::Hidden));
                                });
                            column
                                .spawn((BagCellGives(at), Node { display: Display::None, flex_direction: FlexDirection::Column, ..default() }))
                                .with_children(|under| gives(under, item));
                        });
                }
            });
    }
}

/// Marks worn items and the cursor's row, and shows what that row's pieces give
/// and its digit keys, but in a fight, when nothing goes on or off.
pub fn update_bag(
    mut state: ResMut<CharacterPanelState>,
    player: Query<(&Inventory, &Equipment, Option<&CombatState>), With<Actor>>,
    mut cells: Query<(&BagCell, &mut BackgroundColor)>,
    mut given: Query<(&BagCellGives, &mut Node)>,
    mut keys: Query<(&ChildOf, &mut Visibility), With<BagCellKey>>,
) {
    if !state.visible {
        return;
    }
    let Ok((bag, equipment, combat)) = player.single() else { return };
    if state.bag_row >= rows(bag.items.len()) {
        state.bag_row = 0;
    }
    let in_row = |index: usize| index / BAG_WIDTH == state.bag_row;
    for (cell, mut background) in &mut cells {
        let Some(&item) = bag.items.get(cell.0) else { continue };
        let behind = if equipment.is_worn(item) { WORN } else if in_row(cell.0) { CURSOR_ROW } else { OTHER_ROW };
        background.set_if_neq(BackgroundColor(behind));
    }
    for (cell, mut node) in &mut given {
        let display = if in_row(cell.0) { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
    }
    let fights = combat.is_some_and(|combat| combat.in_combat);
    for (child_of, mut visibility) in &mut keys {
        let shown = !fights && cells.get(child_of.parent()).is_ok_and(|(cell, _)| in_row(cell.0));
        visibility.set_if_neq(if shown { Visibility::Inherited } else { Visibility::Hidden });
    }
}

/// Shows each slot's item by its icon in the line of its quality, or the slot's
/// name when empty.
pub fn update_slots(
    state: Res<CharacterPanelState>,
    asset_server: Res<AssetServer>,
    player: Query<&Equipment, With<Actor>>,
    mut icons: Query<(&mut SlotIcon, &mut ImageNode, &mut Visibility, &ChildOf)>,
    mut squares: Query<&mut BorderColor>,
    mut names: Query<(&SlotText, &mut Visibility), Without<SlotIcon>>,
) {
    if !state.visible {
        return;
    }
    let Ok(equipment) = player.single() else { return };
    for (mut slot, mut image, mut visibility, square) in &mut icons {
        let worn = equipment.worn(slot.slot);
        if slot.shown == worn {
            continue;
        }
        slot.shown = worn;
        if let Some(item) = worn {
            image.image = icon(&asset_server, item);
        }
        *visibility = if worn.is_some() { Visibility::Inherited } else { Visibility::Hidden };
        if let Ok(mut line) = squares.get_mut(square.parent()) {
            *line = BorderColor::all(worn.map_or(UNWORN, quality));
        }
    }
    for (slot, mut visibility) in &mut names {
        let shown = equipment.worn(slot.0).is_none();
        let wanted = if shown { Visibility::Inherited } else { Visibility::Hidden };
        if *visibility != wanted {
            *visibility = wanted;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A piece as good as one can be has a line of its own, and none shares
    /// one with a better.
    #[test]
    fn every_quality_has_a_colour_of_its_own() {
        assert_eq!(QUALITIES.len() as u32, common_bevy::gear::MOST + 1);
        assert!(QUALITIES.iter().enumerate().all(|(k, one)| QUALITIES[..k].iter().all(|other| other != one)));
    }

    #[test]
    fn the_cursor_always_has_a_row_and_wraps_past_the_last() {
        assert_eq!(rows(0), 1);
        assert_eq!(rows(BAG_WIDTH), 1);
        assert_eq!(rows(BAG_WIDTH + 1), 2);
        assert_eq!(rows(2 * BAG_WIDTH), 2);
        assert_eq!((1 + 1) % rows(2 * BAG_WIDTH), 0);
    }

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
}
