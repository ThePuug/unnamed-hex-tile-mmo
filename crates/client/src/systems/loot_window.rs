//! The loot window: the piles on a tile, a cell to each of the tile's
//! slots, so a cell means the same slot whatever
//! is taken or laid round it. A digit looks at what lies in its slot
//! (`inspect`), where Enter takes it and 0 leaves it, and either comes back to the
//! window. With nothing looked at Enter takes everything.

use bevy::prelude::*;

use common_bevy::{
    components::{equipment::{Equipment, Inventory, Lot}, Actor, ActorAttributes},
    settings::Settings,
    tuning::Tuning,
};

use crate::{
    plugins::stone::{slab, ROOM},
    systems::{
        cell::{cell, Marks, CELL, GAP},
        character_panel::Panels,
        gathering::{LootWindow, ENTRY_KEYS, KEYCODE_CLOSE, KEYCODE_TAKE_ALL},
        inspect::{pane, Acts, Does, Looked, WIDE},
        keycap::{hint_column, Hint},
    },
};

/// How tall the pane of what is looked at is, in px.
const PANE: f32 = 350.0;

/// The window's root, there while one is open.
#[derive(Component)]
pub struct LootPanel;

/// Lays the window out while one is open, again whenever what it holds or what is
/// looked at changes.
pub fn update(
    mut commands: Commands,
    assets: Res<AssetServer>,
    (tuning, settings): (Res<Tuning>, Res<Settings>),
    window: Res<LootWindow>,
    player: Query<(&Equipment, &Inventory, Option<&ActorAttributes>), With<Actor>>,
    open: Query<Entity, With<LootPanel>>,
    panels: Single<Entity, With<Panels>>,
) {
    if !window.is_changed() {
        return;
    }
    for open in &open {
        commands.entity(open).despawn();
    }
    let (Some(lying), Ok((worn, bag, attrs))) = (&window.cells, player.single()) else { return };
    let looked = window.looked_at();
    commands
        .spawn((
            LootPanel,
            slab(Node { width: Val::Px(WIDE + 2.0 * ROOM), flex_direction: FlexDirection::Column, row_gap: Val::Px(16.), ..default() }),
            ChildOf(*panels),
        ))
        .with_children(|panel| {
            panel.spawn(Node { column_gap: Val::Px(20.), justify_content: JustifyContent::SpaceBetween, ..default() }).with_children(|top| {
                top.spawn(Node { column_gap: Val::Px(GAP), height: Val::Px(CELL), ..default() }).with_children(|cells| {
                    for (slot, &lot) in lying.iter().enumerate() {
                        let marks = Marks { key: lot.map(|_| crate::caps!(ENTRY_KEYS)[slot]), looked: looked.is_some_and(|(at, _)| at == slot), ..default() };
                        cell(cells, &assets, CELL, lot, marks);
                    }
                });
                if looked.is_none() {
                    hint_column(top, &[Hint::key(crate::cap!(KEYCODE_TAKE_ALL), "take all"), Hint::key(crate::cap!(KEYCODE_CLOSE), "close")], Node { justify_content: JustifyContent::Center, align_items: AlignItems::FlexStart, ..default() });
                }
            });
            if let Some((_, lot)) = looked {
                let level = attrs.map_or(1, |attrs| attrs.total_level());
                // What the bag has no stack or no weight left for stays where it lies
                let room = match lot {
                    Lot::Piece(item) => bag.takes(worn, item.piece, &settings),
                    Lot::Stack(stack) => bag.room_for(worn, stack.kind, &settings) > 0,
                };
                pane(panel, &assets, &tuning, &Looked { lot, worn, level }, Acts { does: Does::Enter("take", room), offers: &[], back: "leave" }, PANE);
            }
        });
}
