//! The character panel's bag tab: what the player carries and does not
//! wear, a stack to a cell, and what it all weighs. A digit looks at the
//! thing in that column of the row, and the pane under the cells shows it
//! (`inspect`) and what Enter does with it: drops it, or
//! while the player looks at a wagon or a storehouse
//! (`settlers::Loading`), loads it on the one or leaves it in the other.
//! A piece is taken apart there too (`upgrade::salvaged`), and one that gives
//! something only as it is asked a second time ([`Salvaging`]).

use bevy::prelude::*;

use common_bevy::components::{
    equipment::{Equipment, Inventory, Item, Lot, BAG_STACKS},
    resources::CombatState,
    Actor, ActorAttributes,
};
use common_bevy::{message::{Event, Try}, tuning::Tuning, upgrade::salvaged};
use common_bevy::settings::{Setting, Settings};

use crate::{
    plugins::{lettering::INK, stone::Stone},
    systems::{
        cell::{self, list, next_row, place, List, Pick, KEYCODE_ROW},
        character_panel::{CharacterPanelState, PanelTab, TabContent},
        drop_panel::{DropChoice, KEYCODE_DROP},
        focus::Panel,
        gathering::ENTRY_KEYS,
        inspect::{pane, Acts, Does, Looked, Offer},
        settlers::{Kept, Loading},
    },
};

/// How tall the pane of what is looked at is, in px.
const PANE: f32 = 346.0;
/// The line that fills with what is carried, in px.
const LINE: Vec2 = Vec2::new(260.0, 11.0);
/// What fills it, and past what a player goes at its own pace with.
const CARRIED: Color = Color::srgb_u8(0xc4, 0xbc, 0xab);
const BURDENED: Color = Color::srgb_u8(0xdd, 0x94, 0x40);

/// Takes apart the piece looked at.
const KEYCODE_SALVAGE: KeyCode = KeyCode::NumpadDivide;

/// The piece looked at, once the player has asked to take it apart and is to
/// ask again.
#[derive(Resource, Default)]
pub struct Salvaging(Option<Item>);

/// What the tab lays out, under its content.
#[derive(Component)]
pub struct Bag;

/// The bag's things in the order the tab lays them out: its pieces in the
/// order the player came by them, then its stacks in the order they came.
fn held(bag: &Inventory, worn: &Equipment) -> Vec<Lot> {
    bag.bagged(worn).map(Lot::Piece).chain(bag.stock.iter().copied().map(Lot::Stack)).collect()
}

/// On the bag tab a digit looks at the thing at that
/// column of the row, or at nothing where there is none; `.`
/// goes down a row; Enter opens the drop
/// panel on the stack looked at, or drops the piece.
pub fn handle_numpad(
    mut keys: crate::systems::help::Keys,
    mut state: ResMut<CharacterPanelState>,
    (mut choice, mut salvaging): (ResMut<DropChoice>, ResMut<Salvaging>),
    loading: Res<Loading>,
    player: Query<(Entity, &Inventory, &Equipment), With<Actor>>,
    mut writer: MessageWriter<Try>,
) {
    // Asked of one piece, it is not asked of the next
    if salvaging.0.is_some_and(|item| state.looked != Some(Pick::Piece(item))) {
        salvaging.0 = None;
    }
    if state.tab != PanelTab::Bag {
        return;
    }
    let Ok((ent, bag, worn)) = player.single() else { return };
    let held = held(bag, worn);
    let mut keys = keys.of(Panel::Character);
    if keys.pressed(KEYCODE_ROW, "Go down a row of the bag") {
        state.row = next_row(state.row, held.len());
    }
    for (column, key) in ENTRY_KEYS.iter().enumerate() {
        if keys.pressed(*key, "Look at the stack in this column") {
            state.looked = held.get(place(state.row, column)).map(|&lot| Pick::of(lot));
        }
    }
    let does = match loading.what() {
        Some(Kept::Wagon) => "Choose how much of the stack looked at to load on the wagon",
        Some(Kept::Store) => "Choose how much of the stack looked at to leave in the storehouse",
        None => "Choose how much of the stack looked at to drop, or drop the piece",
    };
    if keys.pressed(KEYCODE_DROP, does) {
        match state.looked.and_then(|pick| pick.among(held.iter().copied())) {
            Some(Lot::Stack(stack)) => choice.open(stack),
            // A wagon carries materials and no pieces, and a storehouse keeps none
            Some(Lot::Piece(_)) if loading.0.is_some() => {}
            Some(lot @ Lot::Piece(_)) => {
                writer.write(Try { event: Event::Drop { ent, lot } });
            }
            None => {}
        }
        return;
    }
    let Some(Lot::Piece(item)) = state.looked.and_then(|pick| pick.among(held)) else { return };
    if loading.0.is_none() && salvaged(item).is_some() && keys.pressed(KEYCODE_SALVAGE, "Take apart the piece looked at, out of combat; one with stats asks again") {
        if item.gives.quality() > 0 && salvaging.0.is_none() {
            salvaging.0 = Some(item);
        } else {
            writer.write(Try { event: Event::Salvage { ent, item } });
            salvaging.0 = None;
        }
    }
}

/// What taking `item` apart would give, `sure` once it has been asked for, where it
/// comes apart.
fn offer(item: Item, sure: bool, fights: bool) -> Option<Offer> {
    let stacks = salvaged(item)?.into_iter().map(|stack| (stack, true)).collect();
    Some(Offer { key: crate::cap!(KEYCODE_SALVAGE), says: if sure { "sure?" } else { "salvage" }.into(), acts: !fights, gives: true, stacks })
}

/// Spawns the tab's content under `content`, hidden until the tab is chosen.
pub fn spawn_tab(commands: &mut Commands, content: Entity) {
    commands.spawn((TabContent(PanelTab::Bag), Bag, Node { display: Display::None, flex_direction: FlexDirection::Column, row_gap: Val::Px(12.), ..default() }, ChildOf(content)));
}

/// What the tab last laid out: its list, what it weighs against what slows the
/// player and what it can carry, the count being chosen, the wagon or storehouse
/// looked at, what is worn, the player's level and what else may be done with what is
/// looked at.
#[derive(PartialEq)]
pub struct Shown {
    list: List,
    weighs: [u32; 3],
    dropping: Option<common::Stackable>,
    kept: Option<Kept>,
    worn: Equipment,
    level: u32,
    offer: Option<Offer>,
}

/// While the tab shows, lays it out again whenever what the bag holds, the row, what
/// is looked at or the drop panel change.
#[allow(clippy::too_many_arguments)]
pub fn update(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut state: ResMut<CharacterPanelState>,
    choice: Res<DropChoice>,
    settings: Res<Settings>,
    (loading, salvaging, tuning): (Res<Loading>, Res<Salvaging>, Res<Tuning>),
    player: Query<(&Inventory, &Equipment, Option<&ActorAttributes>, Option<&CombatState>), With<Actor>>,
    tab: Single<Entity, With<Bag>>,
    mut shown: Local<Option<Shown>>,
) {
    if !state.visible || state.tab != PanelTab::Bag {
        return;
    }
    let Ok((bag, worn, attrs, combat)) = player.single() else { return };
    let held = held(bag, worn);
    let looked = state.looked.and_then(|pick| pick.among(held.iter().copied()));
    if state.looked.is_some() && looked.is_none() {
        state.looked = None;
    }
    let row = cell::within(state.row, held.len());
    if row != state.row {
        state.row = row;
    }
    let now = Shown {
        list: List { title: "Bag", lots: held.into_iter().map(|lot| (lot, false)).collect(), row, looked: state.looked },
        weighs: [bag.weight(worn), settings.get(Setting::BurdenLimit) as u32, settings.get(Setting::CarryLimit) as u32],
        dropping: choice.0.map(|chosen| chosen.kind),
        kept: loading.what(),
        worn: *worn,
        level: attrs.map_or(1, |attrs| attrs.total_level()),
        offer: match looked {
            Some(Lot::Piece(item)) if loading.0.is_none() => offer(item, salvaging.0.is_some(), combat.is_some_and(|combat| combat.in_combat)),
            _ => None,
        },
    };
    if shown.as_ref() == Some(&now) {
        return;
    }
    commands.entity(*tab).despawn_related::<Children>().with_children(|tab| {
        list(tab, &assets, &now.list);
        let words = |text: String| (Text::new(text), TextFont { font_size: FontSize::Px(17.0), ..default() }, TextColor(INK));
        tab.spawn(Node { align_items: AlignItems::Center, column_gap: Val::Px(12.), ..default() }).with_children(|line| {
            let [carried, slows, most] = now.weighs;
            let slowed = carried > slows;
            line.spawn(words(format!("Carries {carried} of {most}")));
            line.spawn((Node { width: Val::Px(LINE.x), height: Val::Px(LINE.y), ..default() }, Stone::Rail { colour: if slowed { BURDENED } else { CARRIED }, share: (carried as f32 / most.max(1) as f32).min(1.0) }));
            line.spawn(words(if slowed { "slowed by it".into() } else { format!("slowed past {slows}") }));
            line.spawn(Node { flex_grow: 1.0, ..default() });
            line.spawn(words(format!("{} of {BAG_STACKS} stacks", bag.stacks(worn))));
        });
        let Some(lot) = looked else { return };
        let says = now.kept.map_or("drop", |kept| kept.takes());
        let does = match (lot, now.kept) {
            (Lot::Piece(_), Some(kept)) => Does::Nothing(kept.refuses()),
            (Lot::Stack(stack), _) if now.dropping == Some(stack.kind) => Does::Count(choice.0.map_or(0, |chosen| chosen.count), says),
            _ => Does::Enter(says, true),
        };
        pane(tab, &assets, &tuning, &Looked { lot, worn, level: now.level }, Acts { does, offers: now.offer.as_slice(), back: "back" }, PANE);
    });
    *shown = Some(now);
}

#[cfg(test)]
mod tests {
    use super::*;
    use common_bevy::{components::equipment::{make, Piece}, gear::{Gives, Suffix}};

    /// A common piece is taken apart at a press, one with a stat at a second, and a
    /// press on one is no first press on another.
    #[test]
    fn a_piece_with_stats_is_taken_apart_as_it_is_asked_again() {
        use crate::systems::focus::{Focus, Takes};
        let piece = |seed: u8, quality: u32| Item { level: 5, gives: Gives::new(Suffix::Bear, quality), ..Item::of(Piece::named("ranger-vest"), make(0, seed)) };
        let (common, fine, other) = (piece(0, 0), piece(1, 1), piece(2, 1));
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>().init_resource::<crate::systems::help::Help>().init_resource::<bevy::diagnostic::FrameCount>();
        app.init_resource::<DropChoice>().init_resource::<Salvaging>().init_resource::<Loading>().add_message::<Try>();
        let mut focus = Focus::default();
        focus.set(Panel::Character, Some(Takes::Numpad));
        app.insert_resource(focus).insert_resource(CharacterPanelState { visible: true, tab: PanelTab::Bag, ..default() });
        app.add_systems(Update, handle_numpad);
        app.world_mut().spawn((Actor, Equipment::default(), Inventory { items: vec![common, fine, other], ..default() }));
        let mut asks = |item: Item| {
            app.world_mut().resource_mut::<CharacterPanelState>().looked = Some(Pick::Piece(item));
            app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KEYCODE_SALVAGE);
            app.update();
            let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            input.release(KEYCODE_SALVAGE);
            input.clear();
            let asked: Vec<Item> = app.world_mut().resource_mut::<Messages<Try>>().drain().filter_map(|asked| match asked.event {
                Event::Salvage { item, .. } => Some(item),
                _ => None,
            }).collect();
            asked
        };
        assert_eq!(asks(common), [common]);
        assert_eq!(asks(fine), []);
        assert_eq!(asks(other), [], "asked of another");
        assert_eq!(asks(fine), [], "and of the first anew");
        assert_eq!(asks(fine), [fine]);
    }
}
