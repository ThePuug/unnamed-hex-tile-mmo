//! What is looked at, shown one way wherever it is looked at, in the loot window,
//! the equipment or the bag: what it is, and of a piece what it gives beside what is
//! worn where it would go, and how much better or worse that leaves the player. It
//! says what Enter does with it there, what else may be done and what that takes or
//! gives ([`Offer`]), and 0 goes back to where it was looked at from. A piece that fills two slots stands against what is worn in both, together.

use bevy::prelude::*;

use common_bevy::{
    components::equipment::{Equipment, Item, Lot},
    gear::{worth, Stat},
    tuning::Tuning,
};

use crate::{
    plugins::{
        lettering::{heading, number, CREAM, GOLD, INK, LESSER, THREAT},
        signs::{sign, Sign},
        stone::{of_attribute, stage, Stone},
    },
    systems::{
        cell::{cell, stack_icon, Marks},
        gathering::KEYCODE_CLOSE,
        keycap::{keycap, Cap, KEY_WIDTH},
    },
};

/// The pane's width: as wide as a list's row.
pub const WIDE: f32 = 686.0;
/// What a change for the better is written in.
const BETTER: Color = Color::srgb_u8(0x7f, 0xe0, 0xb4);

/// What is looked at, and by whom.
pub struct Looked<'a> {
    pub lot: Lot,
    pub worn: &'a Equipment,
    /// The level of who looks
    pub level: u32,
}

/// What can be done with it.
pub enum Does<'a> {
    /// What Enter does, and whether it would now
    Enter(&'a str, bool),
    /// Enter does it to so many, as they are chosen (`drop_panel`)
    Count(u32, &'a str),
    /// Nothing, for this
    Nothing(&'a str),
}

/// Something else a key does with it, and the stacks that go with that.
#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    pub key: Cap,
    pub says: String,
    /// Whether it would now
    pub acts: bool,
    /// Whether the stacks come of it, and are not what it takes
    pub gives: bool,
    /// Each stack, and whether the player has that much of it
    pub stacks: Vec<(common::Stack, bool)>,
}

/// What the keys do with it, 0 last, which goes `back`.
pub struct Acts<'a> {
    pub does: Does<'a>,
    pub offers: &'a [Offer],
    pub back: &'a str,
}

/// A piece's name: what its cut is called, its stem in words, and its suffix,
/// where it has them.
pub fn title(item: Item) -> String {
    let stem = item.piece.name().replace('-', " ");
    let words: Vec<&str> = item.prefix().into_iter().chain([&*stem]).chain(item.gives.suffix().map(|suffix| suffix.name())).collect();
    let title = words.join(" ");
    title[..1].to_uppercase() + &title[1..]
}

/// What is worn that `item` would take the place of, each once.
fn against(worn: &Equipment, item: Item) -> Vec<Item> {
    let mut off = vec![];
    for held in item.piece.slots().iter().filter_map(|&slot| worn.worn(slot)) {
        if held != item && !off.contains(&held) {
            off.push(held);
        }
    }
    off
}

/// How much of each stat `items` give one of `level`, in the order they come in.
fn given(tuning: &Tuning, items: &[Item], level: u32) -> Vec<(Stat, f32)> {
    let mut sums: Vec<(Stat, f32)> = vec![];
    for item in items {
        for stat in item.gives.stats() {
            let adds = stat.line(tuning) * worth(tuning, *item, level);
            match sums.iter_mut().find(|(held, _)| *held == stat) {
                Some((_, sum)) => *sum += adds,
                None => sums.push((stat, adds)),
            }
        }
    }
    sums
}

/// A line to each stat either gives: what the piece gives of it, what is worn does.
fn compared(this: &[(Stat, f32)], worn: &[(Stat, f32)]) -> Vec<(Stat, Option<f32>, Option<f32>)> {
    let of = |sums: &[(Stat, f32)], stat: Stat| sums.iter().find(|(held, _)| *held == stat).map(|&(_, adds)| adds);
    let other = worn.iter().filter(|(stat, _)| of(this, *stat).is_none());
    this.iter().chain(other).map(|&(stat, _)| (stat, of(this, stat), of(worn, stat))).collect()
}

/// `adds` of `stat` to as many places as it is told in, so that what is told of two
/// and of what parts them agrees.
fn rounded(stat: Stat, adds: f32) -> f32 {
    let places = match stat {
        Stat::Repertoire => 10.0,
        _ if stat.is_amount() => 1.0,
        _ => 1000.0,
    };
    (adds * places).round() / places
}

/// So much of `stat`, as the stat is counted.
fn amount(stat: Stat, adds: f32) -> String {
    match stat {
        Stat::Repertoire => format!("{adds:.1}"),
        _ if stat.is_amount() => format!("{adds:.0}"),
        _ => format!("{:.1}%", adds * 100.0),
    }
}

fn words(text: impl Into<String>, size: f32, colour: Color) -> impl Bundle {
    (Text::new(text), TextFont { font_size: FontSize::Px(size), ..default() }, TextColor(colour))
}

/// Words that stay on their line.
fn short(text: impl Into<String>, colour: Color) -> impl Bundle {
    (words(text, 15.5, colour), TextLayout::no_wrap())
}

/// A thing's picture, and beside it its name and what else there is to it in a line.
fn who(parent: &mut ChildSpawnerCommands, assets: &AssetServer, lot: Lot, side: f32, lead: Option<&str>) {
    parent.spawn(Node { column_gap: Val::Px(14.0), flex_grow: 1.0, flex_basis: Val::Px(0.0), ..default() }).with_children(|who| {
        // Its level stands in the line beside it
        let bare = match lot {
            Lot::Piece(item) => Lot::Piece(Item { level: 0, ..item }),
            stack => stack,
        };
        cell(who, assets, side, Some(bare), Marks::default());
        who.spawn(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(5.0), flex_shrink: 1.0, ..default() }).with_children(|says| {
            if let Some(lead) = lead {
                says.spawn(words(lead, 15.0, LESSER));
            }
            let size = if side > 60.0 { 23.0 } else { 18.0 };
            let name = match lot {
                Lot::Piece(item) => title(item),
                Lot::Stack(stack) => stack.kind.name().into(),
            };
            says.spawn((Text::new(name), heading(size), TextColor(CREAM)));
            says.spawn(Node { align_items: AlignItems::Center, column_gap: Val::Px(8.0), ..default() }).with_children(|line| match lot {
                Lot::Piece(item) => {
                    if let Some(attribute) = item.gives.suffix().and_then(|suffix| suffix.stats()[0].attribute()) {
                        let (base, glow) = of_attribute(Some(attribute));
                        line.spawn((Stone::Hexagon(base.mix(&glow, 0.35)), Node { width: Val::Px(21.0), height: Val::Px(18.0), flex_shrink: 0.0, ..default() }));
                        line.spawn(short(attribute.name(), glow));
                    }
                    if item.level > 0 {
                        line.spawn(short(format!("Level {}", item.level), LESSER));
                    }
                    line.spawn(short(format!("Weighs {}", item.piece.weight()), LESSER));
                }
                Lot::Stack(stack) => {
                    line.spawn(short(format!("Count {}", stack.count), LESSER));
                    line.spawn(short(format!("Weighs {}", stack.weight()), LESSER));
                }
            });
        });
    });
}

/// The widths of the table's columns: a stat's name, what each side gives and the
/// change.
const COLUMNS: [f32; 4] = [148.0, 92.0, 92.0, 118.0];
const LINE: f32 = 25.0;

fn column(line: &mut ChildSpawnerCommands, at: usize, fill: impl FnOnce(&mut ChildSpawnerCommands)) {
    let justify_content = if at == 0 { JustifyContent::FlexStart } else { JustifyContent::FlexEnd };
    line.spawn(Node { width: Val::Px(COLUMNS[at]), justify_content, align_items: AlignItems::Center, column_gap: Val::Px(6.0), ..default() }).with_children(fill);
}

fn table(parent: &mut ChildSpawnerCommands, lines: &[(Stat, Option<f32>, Option<f32>)], compares: bool) {
    let line = || Node { height: Val::Px(LINE), ..default() };
    if compares && !lines.is_empty() {
        parent.spawn(line()).with_children(|head| {
            for (at, says) in ["", "this", "worn", "for you"].into_iter().enumerate() {
                column(head, at, |at| drop(at.spawn(words(says, 15.0, LESSER))));
            }
        });
    }
    for &(stat, this, worn) in lines {
        parent.spawn(line()).with_children(|line| {
            column(line, 0, |at| drop(at.spawn(words(stat.name(), 19.0, LESSER))));
            let says = |adds: Option<f32>| adds.map_or("\u{2013}".to_string(), |adds| format!("+{}", amount(stat, adds)));
            column(line, 1, |at| drop(at.spawn(words(says(this), 19.0, CREAM))));
            if !compares {
                return;
            }
            column(line, 2, |at| drop(at.spawn(words(says(worn), 19.0, LESSER))));
            let change = rounded(stat, this.unwrap_or(0.0)) - rounded(stat, worn.unwrap_or(0.0));
            let told = amount(stat, change.abs());
            column(line, 3, |at| {
                // One too small to be written is none
                if told == amount(stat, 0.0) {
                    at.spawn(words("same", 17.0, LESSER));
                    return;
                }
                let (way, colour) = if change > 0.0 { (Sign::More, BETTER) } else { (Sign::Less, THREAT) };
                at.spawn(sign(way, 13.0, colour));
                at.spawn((Text::new(told), number(19.0), TextColor(colour)));
            });
        });
    }
}

/// Side of a stack's picture beside its count, in px.
const PICTURE: f32 = 29.0;

/// So many of each of an offer's stacks, in a line under what it does.
fn stacks(keys: &mut ChildSpawnerCommands, assets: &AssetServer, offer: &Offer) {
    keys.spawn(Node { margin: UiRect::new(Val::Px(KEY_WIDTH + 10.0), Val::ZERO, Val::Px(-6.0), Val::ZERO), align_items: AlignItems::Center, column_gap: Val::Px(4.0), ..default() }).with_children(|line| {
        for &(stack, enough) in &offer.stacks {
            line.spawn((ImageNode::new(stack_icon(assets, stack.kind)), Node { width: Val::Px(PICTURE), height: Val::Px(PICTURE), flex_shrink: 0.0, ..default() }));
            let count = if offer.gives { format!("+{}", stack.count) } else { stack.count.to_string() };
            let colour = if !enough { THREAT } else if offer.gives { BETTER } else { LESSER };
            line.spawn((Text::new(count), number(17.0), TextColor(colour), Node { margin: UiRect::right(Val::Px(6.0)), ..default() }));
        }
    });
}

/// Lays what is `looked` at under `parent`, in a pane `tall`, with what the keys do
/// there. Returns the pane.
pub fn pane(parent: &mut ChildSpawnerCommands, assets: &AssetServer, tuning: &Tuning, looked: &Looked, acts: Acts, tall: f32) -> Entity {
    let Acts { does, offers, back } = acts;
    let fill = Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() };
    let mut pane = parent.spawn(stage(Node { width: Val::Px(WIDE), height: Val::Px(tall), flex_shrink: 0.0, ..default() }));
    pane.with_children(|pane| {
        pane.spawn((fill.clone(), BackgroundColor(INK.with_alpha(0.5))));
        pane.spawn(Node { padding: UiRect::axes(Val::Px(22.0), Val::Px(17.0)), flex_direction: FlexDirection::Column, row_gap: Val::Px(14.0), ..fill }).with_children(|pane| {
            let (off, lines, compares) = match looked.lot {
                Lot::Piece(item) => {
                    let off = against(looked.worn, item);
                    let lines = compared(&given(tuning, &[item], looked.level), &given(tuning, &off, looked.level));
                    (off, lines, !looked.worn.is_worn(item))
                }
                Lot::Stack(_) => (vec![], vec![], false),
            };
            pane.spawn(Node { column_gap: Val::Px(16.0), min_height: Val::Px(92.0), flex_shrink: 0.0, ..default() }).with_children(|top| {
                who(top, assets, looked.lot, 92.0, None);
                if !off.is_empty() {
                    top.spawn((Node { width: Val::Px(2.0), align_self: AlignSelf::Stretch, ..default() }, BackgroundColor(Color::srgb_u8(0x6a, 0x62, 0x52))));
                    top.spawn(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(6.0), flex_grow: 1.0, flex_basis: Val::Px(0.0), ..default() }).with_children(|worn| {
                        let side = if off.len() > 1 { 44.0 } else { 92.0 };
                        for (at, &item) in off.iter().enumerate() {
                            who(worn, assets, Lot::Piece(item), side, (at == 0).then_some("Worn"));
                        }
                    });
                }
            });
            pane.spawn(Node { flex_grow: 1.0, justify_content: JustifyContent::SpaceBetween, column_gap: Val::Px(20.0), ..default() }).with_children(|foot| {
                foot.spawn(Node { flex_direction: FlexDirection::Column, ..default() }).with_children(|told| table(told, &lines, compares));
                foot.spawn(Node { flex_direction: FlexDirection::Column, justify_content: JustifyContent::FlexEnd, row_gap: Val::Px(10.0), ..default() }).with_children(|keys| {
                    let key = |keys: &mut ChildSpawnerCommands, cap: Cap, says: &str, acts: bool| {
                        keys.spawn(Node { align_items: AlignItems::Center, column_gap: Val::Px(10.0), ..default() }).with_children(|line| {
                            line.spawn(Node { width: Val::Px(KEY_WIDTH), justify_content: JustifyContent::FlexEnd, ..default() }).with_children(|at| drop(keycap(at, cap)));
                            line.spawn(words(says, 19.0, if acts { CREAM } else { CREAM.with_alpha(0.45) }));
                        });
                    };
                    match does {
                        Does::Enter(says, acts) => key(keys, crate::cap!(KeyCode::NumpadEnter), says, acts),
                        Does::Nothing(says) => drop(keys.spawn(words(says, 17.0, GOLD))),
                        Does::Count(count, says) => return crate::systems::drop_panel::spawn_entry(keys, count, says, CREAM),
                    }
                    for offer in offers {
                        key(keys, offer.key, &offer.says, offer.acts);
                        stacks(keys, assets, offer);
                    }
                    key(keys, crate::cap!(KEYCODE_CLOSE), back, true);
                });
            });
        });
    });
    pane.id()
}

#[cfg(test)]
mod tests {
    use super::*;
    use common_bevy::{components::equipment::{make, Piece}, gear::{Gives, Suffix}};

    fn piece(name: &str, gives: Gives) -> Item {
        Item { gives, ..Item::of(Piece::named(name), make(0, 3)) }
    }

    /// A name says what is to be seen of a piece's cut and what it gives, and of a
    /// common one in the common cut neither.
    #[test]
    fn a_piece_is_named_by_its_cut_and_its_suffix() {
        let vest = |cut: u8, gives: Gives| title(Item { gives, ..Item::of(Piece::named("ranger-vest"), make(cut, 3)) });
        assert_eq!(vest(0, Gives::NONE), "Ranger vest");
        assert_eq!(vest(1, Gives::NONE), "Studded ranger vest");
        assert_eq!(vest(0, Gives::new(Suffix::Bear, 1)), "Ranger vest of the Bear");
        assert_eq!(vest(2, Gives::new(Suffix::Owl, 4)), "Strapped ranger vest of the Owl");
    }

    /// One that fills two slots is stood against what it would take off both, and
    /// one that is worn against nothing.
    #[test]
    fn a_piece_is_compared_with_all_it_would_take_the_place_of() {
        let (vest, girdle, cuirass) = (piece("ranger-vest", Gives::NONE), piece("ranger-girdle", Gives::NONE), piece("sentinel-cuirass", Gives::NONE));
        let mut worn = Equipment::default();
        worn.wear(vest);
        worn.wear(girdle);
        let mut off = against(&worn, cuirass);
        off.sort_by_key(|item| item.piece.name());
        assert_eq!(off, [girdle, vest]);
        assert!(against(&worn, vest).is_empty());
        worn.wear(cuirass);
        assert_eq!(against(&worn, girdle), [cuirass], "once, whatever it fills");
    }

    /// A stat either side gives has one line, and two pieces' of one stat are
    /// added.
    #[test]
    fn a_line_stands_for_every_stat_of_either_side() {
        let tuning = Tuning::DEFAULT;
        let (bear, owl) = (Gives::new(Suffix::Bear, 2), Gives::new(Suffix::Owl, 1));
        let one = given(&tuning, &[piece("ranger-vest", bear)], 1);
        let both = given(&tuning, &[piece("ranger-vest", bear), piece("ranger-girdle", bear)], 1);
        assert_eq!(one.len(), 2);
        assert!(one.iter().zip(&both).all(|((stat, one), (same, two))| stat == same && (two - 2.0 * one).abs() < 1e-4));
        assert_eq!(rounded(Stat::Constitution, 25.6) - rounded(Stat::Constitution, 22.6), 3.0, "26 and 23 are told 3 apart");
        let lines = compared(&one, &given(&tuning, &[piece("ranger-girdle", owl)], 1));
        assert_eq!(lines.len(), 3);
        assert!(lines[2].1.is_none() && lines[2].2.is_some());
    }
}
