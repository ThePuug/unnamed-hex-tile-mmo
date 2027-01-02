//! What a list of things is made of, wherever there is one: a cell to a thing,
//! nine to a row and three rows to a page. A piece stands on the ground of the
//! attribute that leads what it gives, with the line of how good it is round it and
//! its level in the corner; a stack on plain ground with its count. A list says
//! nothing else of what it holds: looking at a thing does (`inspect`).

use bevy::prelude::*;

use common_bevy::components::{equipment::{Item, Lot}, Attribute};

use crate::{
    plugins::{
        lettering::{heading, number, Inked, CREAM, GOLD, INK},
        signs::{sign, Sign},
        stone::{Stone, SUNK},
    },
    systems::{
        gathering::ENTRY_KEYS,
        keycap::{corner_keycap, hint_row, Cap, Hint},
    },
};

/// Side of a list's cell, and the room between two, in px.
pub const CELL: f32 = 70.0;
pub const GAP: f32 = 7.0;
/// Cells to a row, one to a digit, and rows to a page.
pub const WIDTH: usize = 9;
const ROWS: usize = 3;
/// The key that takes the digits down a row.
pub const KEYCODE_ROW: KeyCode = KeyCode::NumpadDecimal;

/// How good each piece is, by how many stats it gives: what is round its icon
/// wherever it is shown. The colours players know from other games, plain first.
const QUALITIES: [Color; 5] = [
    Color::srgb_u8(0xc7, 0xc7, 0xc7), Color::srgb_u8(0x4d, 0xcc, 0x4d), Color::srgb_u8(0x5a, 0x95, 0xff), Color::srgb_u8(0xb5, 0x6c, 0xf5), Color::srgb_u8(0xff, 0x8c, 0x1a),
];

fn quality(item: Item) -> Color {
    QUALITIES[(item.gives.quality() as usize).min(QUALITIES.len() - 1)]
}

/// What a look holds on to: a piece, or the stack of a kind however many it
/// holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pick {
    Piece(Item),
    Stack(common::Stackable),
}

impl Pick {
    pub fn of(lot: Lot) -> Pick {
        match lot {
            Lot::Piece(item) => Pick::Piece(item),
            Lot::Stack(stack) => Pick::Stack(stack.kind),
        }
    }

    /// The lot it holds on to among `lots`, where that is still there.
    pub fn among(self, lots: impl IntoIterator<Item = Lot>) -> Option<Lot> {
        lots.into_iter().find(|&lot| Pick::of(lot) == self)
    }
}

/// What is marked on a cell beside what it holds: the key that looks at it, that
/// the piece is worn, and that it is what is looked at.
#[derive(Clone, Copy, Default)]
pub struct Marks {
    pub key: Option<Cap>,
    pub worn: bool,
    pub looked: bool,
}

/// A stackable kind's icon: the build writes a material's under its name.
pub fn stack_icon(assets: &AssetServer, kind: common::Stackable) -> Handle<Image> {
    let common::Stackable::Material(material) = kind;
    assets.load(format!("icons/{}.png", material.stem()))
}

/// What a cell holds: its picture, the attribute its ground is of, the line round it
/// and the number in its corner.
pub struct Holds {
    pub picture: Handle<Image>,
    pub leads: Option<Attribute>,
    pub edge: Color,
    pub count: Option<u32>,
}

impl Holds {
    /// What is neither worn nor counted: its picture and no more.
    pub fn plain(picture: Handle<Image>) -> Holds {
        Holds { picture, leads: None, edge: SUNK, count: None }
    }

    fn of(assets: &AssetServer, lot: Lot) -> Holds {
        match lot {
            Lot::Piece(item) => Holds {
                picture: assets.load(crate::plugins::icon::path(item)),
                leads: item.gives.suffix().and_then(|suffix| suffix.stats()[0].attribute()),
                edge: quality(item),
                count: (item.level > 0).then_some(item.level as u32),
            },
            Lot::Stack(stack) => Holds { count: Some(stack.count), ..Holds::plain(stack_icon(assets, stack.kind)) },
        }
    }
}

/// A cell `side` across under `parent`, holding `lot` or, sunk in the stone,
/// nothing.
pub fn cell<'a>(parent: &'a mut ChildSpawnerCommands, assets: &AssetServer, side: f32, lot: Option<Lot>, marks: Marks) -> EntityCommands<'a> {
    holding(parent, side, lot.map(|lot| Holds::of(assets, lot)), marks)
}

/// A cell `side` across under `parent`, for what is no lot.
pub fn holding<'a>(parent: &'a mut ChildSpawnerCommands, side: f32, holds: Option<Holds>, marks: Marks) -> EntityCommands<'a> {
    let within = |inset: f32| Node {
        position_type: PositionType::Absolute,
        left: Val::Px(inset),
        top: Val::Px(inset),
        width: Val::Px(side - 2.0 * inset),
        height: Val::Px(side - 2.0 * inset),
        ..default()
    };
    let line = |inset: f32, wide: f32| Node { border: UiRect::all(Val::Px(wide)), ..within(inset) };
    let mut cell = parent.spawn(Node { width: Val::Px(side), height: Val::Px(side), flex_shrink: 0.0, ..default() });
    cell.with_children(|cell| {
        if let Some(Holds { picture, leads, edge, count }) = holds {
            cell.spawn((within(0.0), Stone::Ground(leads)));
            cell.spawn((within(0.06 * side), ImageNode::new(picture)));
            // The line lies between two of ink
            cell.spawn((line(0.0, 5.0), BorderColor::all(INK)));
            cell.spawn((line(1.0, 3.0), BorderColor::all(edge)));
            if let Some(count) = count {
                cell.spawn((
                    Text::new(count.to_string()),
                    number(17.0),
                    TextColor(CREAM),
                    Inked,
                    Node { position_type: PositionType::Absolute, right: Val::Px(7.0), bottom: Val::Px(3.0), ..default() },
                ));
            }
        } else {
            cell.spawn((within(0.0), Stone::Well));
        }
        if marks.worn {
            let foot = Node { position_type: PositionType::Absolute, left: Val::Px(5.0), bottom: Val::Px(5.0), width: Val::Px(23.0), height: Val::Px(21.0), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() };
            cell.spawn((foot, Stone::Hexagon(GOLD))).with_child(sign(Sign::Tick, 12.0, INK));
        }
        if marks.looked {
            cell.spawn((line(-5.0, 3.0), BorderColor::all(CREAM)));
        }
        if let Some(key) = marks.key {
            corner_keycap(cell, key);
        }
    });
    cell
}

/// How many rows `count` things stand in, never less than one, so the digits have
/// a row.
fn rows(count: usize) -> usize {
    count.div_ceil(WIDTH).max(1)
}

/// The row after `row` of `count` things, the first after the last.
pub fn next_row(row: usize, count: usize) -> usize {
    (row + 1) % rows(count)
}

/// `row`, or the last there is of `count` things where they have come to fewer.
pub fn within(row: usize, count: usize) -> usize {
    row.min(rows(count) - 1)
}

/// The place, among the things of a list, of its row's `column`.
pub fn place(row: usize, column: usize) -> usize {
    row * WIDTH + column
}

/// A list of things as it is shown.
#[derive(Clone, Debug, PartialEq)]
pub struct List {
    pub title: &'static str,
    /// Each thing, and whether it is worn
    pub lots: Vec<(Lot, bool)>,
    /// The row the digits look along
    pub row: usize,
    pub looked: Option<Pick>,
}

/// Lays `list` under `parent`: its title, the keys that work it, which page of how
/// many it shows, and that page.
pub fn list(parent: &mut ChildSpawnerCommands, assets: &AssetServer, list: &List) {
    let (rows, row) = (rows(list.lots.len()), within(list.row, list.lots.len()));
    let page = row / ROWS;
    parent.spawn(Node { align_items: AlignItems::Center, column_gap: Val::Px(14.0), ..default() }).with_children(|line| {
        line.spawn((Text::new(list.title), heading(21.0), TextColor(INK)));
        let mut keys = vec![];
        if !list.lots.is_empty() {
            keys.push(Hint::range(&crate::caps!(ENTRY_KEYS), "look at"));
        }
        if rows > 1 {
            keys.push(Hint::key(crate::cap!(KEYCODE_ROW), "next row"));
        }
        hint_row(line, None, &keys);
        line.spawn((Text::new(format!("page {} of {}", page + 1, rows.div_ceil(ROWS))), TextFont { font_size: FontSize::Px(17.0), ..default() }, TextColor(INK.with_alpha(if rows > ROWS { 1.0 } else { 0.8 }))));
    });
    parent.spawn(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(GAP), ..default() }).with_children(|grid| {
        for r in page * ROWS..(page + 1) * ROWS {
            grid.spawn(Node { column_gap: Val::Px(GAP), ..default() }).with_children(|line| {
                for column in 0..WIDTH {
                    let held = list.lots.get(place(r, column)).copied();
                    let marks = Marks {
                        key: held.filter(|_| r == row).map(|_| crate::caps!(ENTRY_KEYS)[column]),
                        worn: held.is_some_and(|(_, worn)| worn),
                        looked: held.is_some_and(|(lot, _)| Some(Pick::of(lot)) == list.looked),
                    };
                    cell(line, assets, CELL, held.map(|(lot, _)| lot), marks);
                }
            });
        }
    });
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

    /// The one key goes down the rows, on to the next page behind a page's last, and
    /// behind the last of all to the first.
    #[test]
    fn a_list_is_gone_through_a_row_at_a_time_and_begins_again() {
        let count = ROWS * WIDTH + 1;
        let mut row = 0;
        let pages: Vec<usize> = (0..rows(count)).map(|_| { let page = row / ROWS; row = next_row(row, count); page }).collect();
        assert_eq!(pages, [0, 0, 0, 1]);
        assert_eq!(row, 0);
        assert_eq!(next_row(0, 0), 0, "with nothing in it there is a row all the same");
    }
}
