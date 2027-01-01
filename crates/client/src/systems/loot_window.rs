//! The loot window: the piles on a tile, a cell to each of the tile's
//! slots, right of the middle of the screen while it is open. A cell's digit
//! takes what lies in its slot, so a cell means the same slot whatever
//! is taken or laid round it.

use bevy::prelude::*;

use crate::systems::{
    bag_panel::cell_contents,
    equipment_panel::{edge, gives, CELL, CURSOR_ROW, OTHER_ROW, UNWORN},
    gathering::{LootWindow, ENTRY_KEYS},
};

/// The window's root, spawned with its first open and shown while open.
#[derive(Component)]
pub struct LootPanel;

/// The window's row of cells.
#[derive(Component)]
pub struct LootCells;

/// Shows the window while one is open and lays its cells out again
/// whenever what it holds changes.
pub fn update(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    window: Res<LootWindow>,
    mut panel: Query<&mut Node, With<LootPanel>>,
    cells: Query<Entity, With<LootCells>>,
) {
    if !window.is_changed() {
        return;
    }
    let Some(lying) = &window.cells else {
        if let Ok(mut node) = panel.single_mut() {
            node.display = Display::None;
        }
        return;
    };
    let cells = match (panel.single_mut(), cells.single()) {
        (Ok(mut node), Ok(cells)) => {
            node.display = Display::Flex;
            commands.entity(cells).despawn_related::<Children>();
            cells
        }
        _ => spawn(&mut commands),
    };
    for (slot, lot) in lying.iter().enumerate() {
        // What a piece gives stands under its cell
        let column = commands.spawn((Node { flex_direction: FlexDirection::Column, width: Val::Px(CELL), row_gap: Val::Px(2.), ..default() }, ChildOf(cells))).id();
        commands
            .spawn((
                Node {
                    width: Val::Px(CELL),
                    height: Val::Px(CELL),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    border: UiRect::all(Val::Px(2.)),
                    border_radius: BorderRadius::all(Val::Px(4.)),
                    ..default()
                },
                BackgroundColor(if lot.is_some() { CURSOR_ROW } else { OTHER_ROW }),
                BorderColor::all(edge(*lot)),
                ChildOf(column),
            ))
            .with_children(|cell| {
                if let Some(lot) = lot {
                    cell_contents(cell, &asset_server, *lot, 1.0);
                    crate::systems::keycap::corner_keycap(cell, crate::caps!(ENTRY_KEYS)[slot]);
                }
            });
        if let Some(common_bevy::components::equipment::Lot::Piece(item)) = *lot {
            commands.entity(column).with_children(|under| gives(under, item));
        }
    }
}

/// Spawns the window, shown, and returns its row of cells: the cells on
/// the left, and down the right the keys that take everything and close.
fn spawn(commands: &mut Commands) -> Entity {
    let mut cells = Entity::PLACEHOLDER;
    commands
        .spawn((
            LootPanel,
            Node {
                position_type: PositionType::Absolute,
                top: Val::Percent(45.),
                left: Val::Percent(60.),
                flex_direction: FlexDirection::Row,
                column_gap: Val::Px(10.),
                padding: UiRect::all(Val::Px(10.)),
                border_radius: BorderRadius::all(Val::Px(6.)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.05, 0.05, 0.05, 0.95)),
        ))
        .with_children(|panel| {
            cells = panel
                .spawn((LootCells, Node { flex_direction: FlexDirection::Row, column_gap: Val::Px(4.), ..default() }))
                .id();
            panel
                .spawn(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(4.), ..default() })
                .with_children(|buttons| {
                    use crate::systems::keycap::Hint;
                    for hint in [Hint::key(crate::cap!(crate::systems::gathering::KEYCODE_TAKE_ALL), "take all"), Hint::key(crate::cap!(crate::systems::gathering::KEYCODE_CLOSE), "close")] {
                        buttons
                            .spawn((
                                Node {
                                    width: Val::Px(140.),
                                    height: Val::Px((CELL - 4.0) / 2.0),
                                    justify_content: JustifyContent::SpaceBetween,
                                    align_items: AlignItems::Center,
                                    padding: UiRect::horizontal(Val::Px(8.)),
                                    column_gap: Val::Px(6.),
                                    border: UiRect::all(Val::Px(1.)),
                                    border_radius: BorderRadius::all(Val::Px(4.)),
                                    ..default()
                                },
                                BackgroundColor(OTHER_ROW),
                                BorderColor::all(UNWORN),
                            ))
                            .with_children(|b| crate::systems::keycap::hint_row(b, None, &[hint]));
                    }
                });
        });
    cells
}
