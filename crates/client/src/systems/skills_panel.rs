//! The character panel's skills tab, worked as the equipment tab is: the
//! bar in slots as the action bar draws them, laid as their keys lie on the
//! keyboard, a picture whose caps name no key; every
//! skill a bar may hold in a slot of the same look under its name, in a
//! row of its kind, `.` stepping through the rows and a digit picking from
//! the row shown; then a bar key puts the skill picked on it, any skill on
//! any key, or takes it off the key it is on, sent to the server at once
//! (`Event::SetLoadout`), which takes it out of combat. One the character may
//! not change its bar for (`Loadout::changes_to`) is never sent. The skills past
//! what its Repertoire carries stand grey on the bar. Under the bar, its
//! load against that Repertoire, red where it is more; beside it, the skill
//! picked as a card: its name and its load, endurance, activation and recharge
//! in pills over its icon, its kind, and what it does.

use bevy::prelude::*;

use common_bevy::{
    components::{entity_type::actor::Approach, loadout::Loadout, resources::CombatState, ActorAttributes},
    message::{AbilityType, Do, Event as GameEvent, SkillKind, Try},
    tuning::Tuning,
};

use crate::{
    components::Viewed,
    plugins::{lettering::GOLD, stone::{framed, Edge, Stone}},
    systems::{
        action_bar::{icon_path, slot_frame, SlotEdge, SlotIcon, SlotKeybind, KEYS},
        character_panel::{CharacterPanelState, PanelTab, TabContent},
        focus::Panel,
        gathering::ENTRY_KEYS,
        keycap::{hint_row, Hint},
        skill_text::{does, name, seconds, sentence},
    },
};

const KEYCODE_NEXT_ROW: KeyCode = KeyCode::NumpadDecimal;

/// The rows of skills, a kind each
const ROWS: [SkillKind; 5] = [SkillKind::Strike, SkillKind::Defence, SkillKind::Stance, SkillKind::Wound, SkillKind::Rune];

const PICKED: Color = GOLD;
const PLAIN: Color = Color::srgb(0.85, 0.85, 0.85);
const DIM: Color = Color::srgb(0.5, 0.5, 0.5);
const REFUSED: Color = Color::srgb(0.9, 0.45, 0.35);
/// The stone of a skill that is not on the bar
const OFF_BAR: Color = Color::srgb(0.3, 0.28, 0.24);
/// The card: landscape, its icon the art beside its text
const CARD_WIDTH: f32 = 440.0;
const ART_PX: f32 = 112.0;
/// A cost's pill, wide enough for its longest number, an activation to a
/// tenth: 1.5s
const PILL_WIDTH: f32 = 48.0;
const PILL_HEIGHT: f32 = 26.0;
const CARD_FILL: Color = Color::srgb(0.13, 0.12, 0.10);
const CARD_EDGE: Color = Color::srgb(0.62, 0.50, 0.30);
const TITLE_FILL: Color = Color::srgb(0.24, 0.21, 0.17);
const TEXT_FILL: Color = Color::srgb(0.19, 0.18, 0.15);
const TITLE: Color = Color::srgb(0.96, 0.92, 0.82);
/// The pills a skill's costs stand in: load violet, endurance green,
/// activation yellow as its bar is, recharge blue, each number dark on it
const LOAD: Color = Color::srgb(0.72, 0.56, 0.86);
const ENDURANCE: Color = Color::srgb(0.30, 0.66, 0.30);
const ACTIVATION: Color = Color::srgb(0.90, 0.76, 0.20);
const RECHARGE: Color = Color::srgb(0.45, 0.62, 0.85);
const ON_COST: Color = Color::srgb(0.08, 0.08, 0.06);
const RULES_FONT: f32 = 15.0;
/// Side of the picture in one of the bar's slots in the tab, and the room
/// between them
const SLOT_PX: f32 = 66.0;
const SLOT_GAP_PX: f32 = 10.0;
/// That of a row's, and the width of its tile: the slot over its name
const POOL_PX: f32 = 54.0;
const TILE_PX: f32 = POOL_PX + 32.0;
const NAME_FONT: f32 = 13.0;
/// A name's room: two lines, whichever it takes, so no row shifts as
/// another is shown
const NAME_PX: f32 = 2.0 * NAME_FONT * 1.3;

/// The tab's picture of the bar, its slots laid anew as the bar changes.
#[derive(Component)]
pub struct PanelBar;

/// One of the bar's slots in the tab, by its place on the bar.
#[derive(Component)]
pub struct BarSlot(pub usize);

/// A skill of a row, by its row and its place in it: on its slot and on
/// its name.
#[derive(Clone, Copy, Component)]
pub struct PoolEntry {
    row: usize,
    column: usize,
}

/// The card of the skill picked, shown while one is.
#[derive(Component)]
pub struct SkillCard;

/// What a text of the card says of the skill picked, or, under it, why the
/// skill stays off the bar for now.
#[derive(Clone, Copy, Component)]
pub enum Said {
    Name,
    Load,
    Endurance,
    Activation,
    Recharge,
    Kind,
    Does,
    Refusal,
}

/// The bar's load against the Repertoire that carries it, under the tab's
/// bar: "12/15", and the load of a skill picked that the bar does not
/// hold beside it, "+3".
#[derive(Component)]
pub struct BarLoad;

/// What a skill's load shows as: whole where it is whole, else to a tenth
fn load(load: f32) -> String {
    let tenths = (load * 10.0).round() / 10.0;
    if tenths.fract() == 0.0 { format!("{tenths:.0}") } else { format!("{tenths:.1}") }
}

/// The card's art: the skill picked's icon, loaded as the skill changes.
#[derive(Component, Default)]
pub struct CardArt(Option<AbilityType>);

/// The Approaches in the order every row stands in
const COLUMNS: [Approach; 6] = [Approach::Direct, Approach::Subversive, Approach::Opportunistic, Approach::Vigilant, Approach::Binding, Approach::Fluid];

/// The skills of row `row`: those of its kind a bar may hold, Approach by
/// Approach ([`COLUMNS`]) and a skill of none after them.
fn row(row: usize) -> Vec<AbilityType> {
    let column = |ability: &AbilityType| ability.approach().and_then(|approach| COLUMNS.iter().position(|&held| held == approach)).unwrap_or(COLUMNS.len());
    let mut skills: Vec<AbilityType> = Loadout::pool().filter(|ability| ability.kind() == ROWS[row]).collect();
    skills.sort_by_key(column);
    skills
}

fn kind_name(kind: SkillKind) -> &'static str {
    match kind {
        SkillKind::Strike => "Strikes",
        SkillKind::Defence => "Defences",
        SkillKind::Stance => "Stances",
        SkillKind::Wound => "Wounds",
        SkillKind::Rune => "Runes",
        SkillKind::Blow => "Blows",
    }
}

fn text(color: Color, size: f32) -> (Text, TextFont, TextColor) {
    (Text::new(""), TextFont { font_size: FontSize::Px(size), ..default() }, TextColor(color))
}

/// The tile of `entry` under `parent`: its skill's slot, the digit that
/// picks it in the corner, over its name.
fn pool_tile(parent: &mut ChildSpawnerCommands, entry: PoolEntry, asset_server: &AssetServer) {
    let skill = row(entry.row)[entry.column];
    parent
        .spawn(Node { width: Val::Px(TILE_PX), flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: Val::Px(2.), ..default() })
        .with_children(|tile| {
            slot_frame(tile, crate::caps!(ENTRY_KEYS)[entry.column], Some(asset_server.load(icon_path(skill))), POOL_PX, true).insert(entry);
            tile.spawn((
                entry,
                Text::new(name(skill)),
                TextFont { font_size: FontSize::Px(NAME_FONT), ..default() },
                TextColor(PLAIN),
                TextLayout::justify(Justify::Center),
                Node { width: Val::Px(TILE_PX), height: Val::Px(NAME_PX), ..default() },
            ));
        });
}

/// A pill of `fill` under `parent`, a cost's number on it, one size
/// whatever the number.
fn cost_pill(parent: &mut ChildSpawnerCommands, said: Said, fill: Color) {
    parent
        .spawn((
            Node {
                width: Val::Px(PILL_WIDTH),
                height: Val::Px(PILL_HEIGHT),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                border: UiRect::all(Val::Px(2.)),
                border_radius: BorderRadius::MAX,
                ..default()
            },
            BackgroundColor(fill),
            BorderColor::all(ON_COST),
        ))
        .with_children(|pill| {
            pill.spawn((said, text(ON_COST, 13.0)));
        });
}

/// The card under `parent`, hidden until a skill is picked: a title bar
/// with its name and its cost pills, then its icon framed as the art
/// beside a box with its kind over what it does.
fn spawn_card(parent: &mut ChildSpawnerCommands) {
    parent
        .spawn((
            SkillCard,
            Visibility::Hidden,
            Node {
                width: Val::Px(CARD_WIDTH),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.),
                padding: UiRect::all(Val::Px(6.)),
                border: UiRect::all(Val::Px(3.)),
                border_radius: BorderRadius::all(Val::Px(10.0)),
                ..default()
            },
            BackgroundColor(CARD_FILL),
            BorderColor::all(CARD_EDGE),
        ))
        .with_children(|card| {
            card.spawn((
                Node {
                    flex_direction: FlexDirection::Row,
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    padding: UiRect::axes(Val::Px(10.), Val::Px(4.)),
                    border: UiRect::all(Val::Px(1.)),
                    border_radius: BorderRadius::all(Val::Px(6.0)),
                    ..default()
                },
                BackgroundColor(TITLE_FILL),
                BorderColor::all(CARD_EDGE),
            ))
            .with_children(|bar| {
                bar.spawn((Said::Name, text(TITLE, 18.0)));
                bar.spawn(Node { flex_direction: FlexDirection::Row, column_gap: Val::Px(6.), ..default() }).with_children(|costs| {
                    cost_pill(costs, Said::Load, LOAD);
                    cost_pill(costs, Said::Endurance, ENDURANCE);
                    cost_pill(costs, Said::Activation, ACTIVATION);
                    cost_pill(costs, Said::Recharge, RECHARGE);
                });
            });
            card.spawn(Node { flex_direction: FlexDirection::Row, column_gap: Val::Px(8.), ..default() }).with_children(|body| {
                body.spawn((
                    Node { border: UiRect::all(Val::Px(2.)), flex_shrink: 0.0, align_self: AlignSelf::FlexStart, ..default() },
                    BorderColor::all(CARD_EDGE),
                ))
                .with_children(|frame| {
                    frame.spawn((CardArt::default(), ImageNode::default(), Node { width: Val::Px(ART_PX), height: Val::Px(ART_PX), ..default() }));
                });
                body.spawn((
                    Node {
                        flex_direction: FlexDirection::Column,
                        flex_grow: 1.0,
                        row_gap: Val::Px(6.),
                        // As tall as the art, whatever the skill says, so
                        // no skill's card stands taller than another's
                        height: Val::Px(ART_PX + 4.0),
                        overflow: Overflow::clip(),
                        padding: UiRect::all(Val::Px(8.)),
                        border: UiRect::all(Val::Px(1.)),
                        border_radius: BorderRadius::all(Val::Px(6.0)),
                        ..default()
                    },
                    BackgroundColor(TEXT_FILL),
                    BorderColor::all(CARD_EDGE),
                ))
                .with_children(|rules| {
                    rules.spawn((Said::Kind, text(DIM, 13.0)));
                    rules.spawn((Said::Does, text(PLAIN, RULES_FONT)));
                });
            });
        });
}

/// Spawns the tab's content under `content`, hidden until the tab is chosen.
pub fn spawn_tab(commands: &mut Commands, content: Entity, asset_server: &AssetServer) {
    commands
        .spawn((
            TabContent(PanelTab::Skills),
            Node { display: Display::None, flex_direction: FlexDirection::Column, row_gap: Val::Px(10.), ..default() },
            ChildOf(content),
        ))
        .with_children(|tab| {
            hint_row(tab, None, &[
                Hint::key(crate::cap!(KEYCODE_NEXT_ROW), "next row"),
                Hint::range(&crate::caps!(ENTRY_KEYS), "pick"),
                Hint::range(&crate::caps!(KEYS), "put it on that key, or take it off its own, out of combat"),
            ]);
            // The bar, and beside it what the skill picked is
            tab.spawn(Node { flex_direction: FlexDirection::Row, column_gap: Val::Px(20.), ..default() }).with_children(|top| {
                top.spawn(Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: Val::Px(6.), ..default() }).with_children(|bar| {
                    bar.spawn((
                        Node {
                            display: Display::Grid,
                            grid_template_columns: RepeatedGridTrack::px(KEYS.len() / 2, framed(SLOT_PX).0),
                            column_gap: Val::Px(SLOT_GAP_PX),
                            row_gap: Val::Px(SLOT_GAP_PX),
                            ..default()
                        },
                        PanelBar,
                    ));
                    bar.spawn((BarLoad, text(PLAIN, 16.0)));
                });
                top.spawn(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(8.), ..default() }).with_children(|side| {
                    spawn_card(side);
                    side.spawn((Said::Refusal, text(REFUSED, 14.0)));
                });
            });
            tab.spawn(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(6.), ..default() }).with_children(|rows| {
                for (at, kind) in ROWS.into_iter().enumerate() {
                    rows.spawn(Node { flex_direction: FlexDirection::Row, align_items: AlignItems::FlexStart, ..default() }).with_children(|line| {
                        line.spawn((Text::new(kind_name(kind)), TextFont { font_size: FontSize::Px(14.0), ..default() }, TextColor(DIM), Node { width: Val::Px(80.0), ..default() }));
                        for column in 0..row(at).len() {
                            pool_tile(line, PoolEntry { row: at, column }, asset_server);
                        }
                    });
                }
            });
        });
}

/// On the skills tab: `.` shows the next row of skills,
/// letting the one picked go; a digit picks the skill in its column of the
/// row shown, or lets it go if it is the one picked.
pub fn handle_numpad(
    mut keys: crate::systems::help::Keys,
    mut state: ResMut<CharacterPanelState>,
) {
    if state.tab != PanelTab::Skills || !state.visible {
        return;
    }
    let mut keys = keys.of(Panel::Character);
    if keys.pressed(KEYCODE_NEXT_ROW, "Show the next row of skills") {
        state.skill_row = (state.skill_row + 1) % ROWS.len();
        state.picked = None;
    }
    let skills = row(state.skill_row);
    for (column, key) in ENTRY_KEYS.iter().enumerate() {
        if !keys.pressed(*key, "Pick the skill in this column, to put on a bar key") {
            continue;
        }
        let Some(&skill) = skills.get(column) else { continue };
        state.picked = (state.picked != Some(skill)).then_some(skill);
    }
}

/// The bar `held` becomes as `skill` is picked and key `at` pressed: the
/// key emptied where it holds that skill, else the skill on it.
fn pressed(held: &Loadout, skill: AbilityType, at: usize) -> Loadout {
    if held.0[at] == Some(skill) { held.cleared(at) } else { held.placed(skill, at) }
}

/// A bar key pressed while a skill is picked puts it there, or takes it
/// off the key it is on, out of combat: the bar is sent, and the skill let
/// go. A bar the character may not change its own for (`Loadout::changes_to`)
/// is not sent, and the skill stays picked for another key. In combat the key
/// does nothing and the skill stays picked.
pub fn place(
    mut commands: Commands,
    mut keys: crate::systems::help::Keys,
    mut state: ResMut<CharacterPanelState>,
    tuning: Res<Tuning>,
    player: Query<(Entity, &Loadout, Option<&ActorAttributes>, Option<&CombatState>), With<Viewed>>,
    mut writer: MessageWriter<Try>,
) {
    let Some(skill) = state.placing() else { return };
    let Ok((ent, held, attrs, combat)) = player.single() else { return };
    let attrs = attrs.copied().unwrap_or_default();
    let fighting = combat.is_some_and(|combat| combat.in_combat);
    let mut keys = keys.of(Panel::Character);
    for (at, key) in KEYS.into_iter().enumerate() {
        let bar = pressed(held, skill, at);
        let changes = held.changes_to(&bar, &tuning, &attrs);
        let does = match (held.0[at] == Some(skill), changes) {
            (true, _) => format!("Take {} off this key", name(skill)),
            (false, true) => format!("Put {} on this key", name(skill)),
            (false, false) => format!("{} on this key is more than your Repertoire carries", name(skill)),
        };
        let does = if fighting { format!("{does}, once out of combat") } else { does };
        if !keys.pressed(key, does) || fighting {
            continue;
        }
        if !changes {
            commands.write_message(crate::plugins::sfx::Play::refused());
            return;
        }
        if bar != *held {
            writer.write(Try { event: GameEvent::SetLoadout { ent, loadout: bar } });
        }
        state.picked = None;
        return;
    }
}

/// Puts the bar the server says an actor holds now on that actor, asked
/// for or not.
pub fn handle_loadout_taken(mut reader: MessageReader<Do>, mut player: Query<&mut Loadout>) {
    for message in reader.read() {
        let GameEvent::SetLoadout { ent, loadout } = &message.event else { continue };
        if let Ok(mut held) = player.get_mut(*ent) {
            *held = *loadout;
        }
    }
}

/// Lays the tab's bar anew as the bar the player holds changes: a slot
/// for each key as the action bar draws it, its cap naming no key.
pub fn sync_bar(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    player: Query<&Loadout, With<Viewed>>,
    bar: Query<Entity, With<PanelBar>>,
    mut shown: Local<Option<Loadout>>,
) {
    let (Ok(held), Ok(bar)) = (player.single(), bar.single()) else { return };
    if *shown == Some(*held) {
        return;
    }
    *shown = Some(*held);
    commands.entity(bar).despawn_related::<Children>();
    commands.entity(bar).with_children(|bar| {
        for (at, (key, skill)) in crate::caps!(KEYS).into_iter().zip(held.0).enumerate() {
            slot_frame(bar, key, skill.map(|skill| asset_server.load(icon_path(skill))), SLOT_PX, false).insert(BarSlot(at));
        }
    });
}

/// Marks the skill picked, on the bar and in its row; shows the digits on
/// the row shown and dims the rest; marks each skill on the bar, and each
/// empty key apart from a held one, and dims on the bar what is past its
/// holder's Repertoire.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn update(
    state: Res<CharacterPanelState>,
    tuning: Res<Tuning>,
    player: Query<(&Loadout, Option<&ActorAttributes>), With<Viewed>>,
    slots: Query<(&BarSlot, &Children)>,
    entries: Query<(&PoolEntry, &Children)>,
    mut names: Query<(&PoolEntry, &mut TextColor), With<Text>>,
    mut edges: Query<&mut Stone, With<SlotEdge>>,
    mut icons: Query<&mut ImageNode, With<SlotIcon>>,
    mut digits: Query<&mut Visibility, With<SlotKeybind>>,
) {
    if !state.visible || state.tab != PanelTab::Skills {
        return;
    }
    let Ok((held, attrs)) = player.single() else { return };
    let attrs = attrs.copied().unwrap_or_default();
    for (slot, children) in &slots {
        let skill = held.0[slot.0];
        let carried = skill.is_some_and(|skill| held.carries(skill, &tuning, &attrs));
        let edge = match skill {
            None => Edge::Empty,
            _ if state.picked == skill => Edge::Of(PICKED),
            _ if carried => Edge::Plain,
            _ => Edge::Of(OFF_BAR),
        };
        for &child in children {
            if let Ok(mut stone) = edges.get_mut(child) {
                stone.set_if_neq(Stone::Frame(edge));
            }
            if let Ok(mut icon) = icons.get_mut(child) {
                let tint = if carried { Color::WHITE } else { DIM };
                if icon.color != tint {
                    icon.color = tint;
                }
            }
        }
    }
    for (entry, children) in &entries {
        let skill = row(entry.row)[entry.column];
        let shown = entry.row == state.skill_row;
        let edge = if state.picked == Some(skill) { Edge::Of(PICKED) } else if held.holds(skill) { Edge::Plain } else { Edge::Of(OFF_BAR) };
        for &child in children {
            if let Ok(mut stone) = edges.get_mut(child) {
                stone.set_if_neq(Stone::Frame(edge));
            }
            if let Ok(mut icon) = icons.get_mut(child) {
                let tint = if shown { Color::WHITE } else { DIM };
                if icon.color != tint {
                    icon.color = tint;
                }
            }
            if let Ok(mut digit) = digits.get_mut(child) {
                digit.set_if_neq(if shown { Visibility::Inherited } else { Visibility::Hidden });
            }
        }
    }
    for (entry, mut color) in &mut names {
        let skill = row(entry.row)[entry.column];
        let tint = if state.picked == Some(skill) { PICKED } else if entry.row == state.skill_row { PLAIN } else { DIM };
        color.set_if_neq(TextColor(tint));
    }
}

/// Shows the card of the skill picked, and under it why the skill stays
/// off the bar while the player fights; with none picked, no card. Under
/// the bar, its load against the Repertoire, red where that is more than it
/// carries, or would be with the skill picked on an empty key.
#[allow(clippy::too_many_arguments)]
pub fn update_card(
    state: Res<CharacterPanelState>,
    tuning: Res<Tuning>,
    asset_server: Res<AssetServer>,
    player: Query<(Option<&Loadout>, Option<&ActorAttributes>, Option<&CombatState>), With<Viewed>>,
    mut card: Query<&mut Visibility, With<SkillCard>>,
    mut texts: Query<(&Said, &mut Text), Without<BarLoad>>,
    mut carried: Query<(&mut Text, &mut TextColor), With<BarLoad>>,
    mut art: Query<(&mut CardArt, &mut ImageNode)>,
) {
    if !state.visible || state.tab != PanelTab::Skills {
        return;
    }
    let Ok((held, attrs, combat)) = player.single() else { return };
    let attrs = attrs.copied().unwrap_or_default();
    if let Ok(mut visibility) = card.single_mut() {
        visibility.set_if_neq(if state.picked.is_some() { Visibility::Inherited } else { Visibility::Hidden });
    }
    let fighting = combat.is_some_and(|combat| combat.in_combat);
    for (said, mut text) in &mut texts {
        let now = match (said, state.picked) {
            (Said::Refusal, Some(_)) if fighting => "In combat: the bar changes once out of it".to_string(),
            (Said::Refusal, _) | (_, None) => String::new(),
            (Said::Name, Some(skill)) => name(skill),
            (Said::Load, Some(skill)) => load(tuning.load(skill)),
            (Said::Endurance, Some(skill)) => format!("{:.0}", tuning.cost(skill)),
            (Said::Activation, Some(skill)) => seconds(tuning.activation(skill)),
            (Said::Recharge, Some(skill)) => seconds(tuning.recharge(skill)),
            (Said::Kind, Some(skill)) => kind_line(skill).to_string(),
            (Said::Does, Some(skill)) => sentence(&does(skill, &attrs, &tuning)),
        };
        if text.0 != now {
            text.0 = now;
        }
    }
    if let (Ok((mut text, mut color)), Some(held)) = (carried.single_mut(), held) {
        let (now, fits) = bar_load(held, state.picked, &attrs, &tuning);
        if text.0 != now {
            text.0 = now;
        }
        color.set_if_neq(TextColor(if fits { PLAIN } else { REFUSED }));
    }
    if let (Ok((mut shown, mut image)), Some(skill)) = (art.single_mut(), state.picked) {
        if shown.0 != Some(skill) {
            shown.0 = Some(skill);
            image.image = asset_server.load(icon_path(skill));
        }
    }
}

/// What stands under the bar `held` for an actor with `attrs`: its load
/// against the Repertoire, and beside it the load of the skill `picked`
/// where the bar does not hold it; and whether the bar, with that skill on
/// an empty key, is carried whole.
fn bar_load(held: &Loadout, picked: Option<AbilityType>, attrs: &ActorAttributes, tuning: &Tuning) -> (String, bool) {
    let (carried, most) = (held.load(tuning), attrs.repertoire(tuning));
    match picked.filter(|&skill| !held.holds(skill)).map(|skill| tuning.load(skill)) {
        Some(more) => (format!("{}/{} +{}", load(carried), load(most), load(more)), carried + more <= most + f32::EPSILON),
        None => (format!("{}/{}", load(carried), load(most)), carried <= most + f32::EPSILON),
    }
}

/// A card's kind line
fn kind_line(skill: AbilityType) -> &'static str {
    match skill.kind() {
        SkillKind::Strike => "Strike",
        SkillKind::Defence => "Defence",
        SkillKind::Stance => "Stance",
        SkillKind::Wound => "Wound",
        SkillKind::Rune => "Rune",
        SkillKind::Blow => "Blow",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the panel shows is drawn again as its state changes, so a shut
    /// one that changed each frame would be laid out each frame.
    #[test]
    fn a_panel_no_key_works_is_not_changed() {
        #[derive(Resource, Default)]
        struct Changes(u32);
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<crate::systems::help::Help>()
            .init_resource::<bevy::diagnostic::FrameCount>()
            .init_resource::<crate::systems::focus::Focus>()
            .init_resource::<CharacterPanelState>()
            .init_resource::<Changes>()
            .add_systems(Update, (handle_numpad, |state: Res<CharacterPanelState>, mut changes: ResMut<Changes>| changes.0 += u32::from(state.is_changed())).chain());
        for _ in 0..4 {
            app.update();
        }
        assert_eq!(app.world().resource::<Changes>().0, 1, "only as it was made");
    }

    #[test]
    fn a_skill_picked_is_let_go_as_another_tab_shows() {
        let picked = Loadout::pool().next();
        let mut state = CharacterPanelState { visible: true, tab: PanelTab::Skills, picked, ..default() };
        assert_eq!(state.placing(), picked);
        state.show(PanelTab::Equipment);
        assert_eq!(state.picked, None);
    }

    #[test]
    fn the_rows_hold_every_skill_a_bar_may_once_and_each_fits_the_digits() {
        let rows: Vec<AbilityType> = (0..ROWS.len()).flat_map(row).collect();
        assert_eq!(rows.len(), Loadout::pool().count());
        assert!(Loadout::pool().all(|skill| rows.contains(&skill)));
        assert!((0..ROWS.len()).all(|at| !row(at).is_empty() && row(at).len() <= ENTRY_KEYS.len()));
        for (at, kind) in ROWS.into_iter().enumerate() {
            assert!(!ROWS[..at].contains(&kind), "{kind:?} has one row");
            assert!(row(at).iter().all(|skill| skill.kind() == kind));
        }
    }

    #[test]
    fn every_row_stands_in_the_one_order_of_approaches() {
        let place = |skill: &AbilityType| skill.approach().and_then(|approach| COLUMNS.iter().position(|&held| held == approach)).unwrap_or(COLUMNS.len());
        for at in 0..ROWS.len() {
            let skills = row(at);
            assert!(skills.windows(2).all(|pair| place(&pair[0]) <= place(&pair[1])), "{:?}", ROWS[at]);
        }
    }

    #[test]
    fn a_bar_key_takes_the_skill_picked_or_lets_go_the_one_it_holds() {
        let held = Loadout::DEFAULT;
        let on = held.0.iter().position(|key| key.is_some()).unwrap();
        let skill = held.0[on].unwrap();
        let emptied = pressed(&held, skill, on);
        assert_eq!(emptied.0[on], None, "its own key lets it go");
        assert!(!emptied.holds(skill) && emptied.sound());
        let empty = held.0.iter().position(|key| key.is_none()).unwrap();
        let fresh = Loadout::pool().find(|&skill| !held.holds(skill)).unwrap();
        assert_eq!(pressed(&held, fresh, empty).0[empty], Some(fresh));
        assert_eq!(pressed(&held, skill, empty).0[empty], Some(skill), "another key takes it from where it was");
    }

    #[test]
    fn the_bar_says_its_load_against_the_repertoire_and_what_a_skill_picked_adds() {
        let tuning = Tuning::DEFAULT;
        let attrs = ActorAttributes::default();
        let held = Loadout::DEFAULT;
        let (plain, fits) = bar_load(&held, None, &attrs, &tuning);
        assert!(fits && plain == format!("{}/{}", load(held.load(&tuning)), load(attrs.repertoire(&tuning))), "{plain}");
        let on_bar = held.skills().next().unwrap();
        assert_eq!(bar_load(&held, Some(on_bar), &attrs, &tuning), (plain.clone(), true), "a skill held adds nothing");
        let fresh = Loadout::pool().find(|&skill| !held.holds(skill)).unwrap();
        let (adding, _) = bar_load(&held, Some(fresh), &attrs, &tuning);
        assert!(adding.starts_with(&plain) && adding.contains('+'), "{adding}");
        let mut full = held;
        for at in 0..full.0.len() {
            if full.0[at].is_none() {
                full.0[at] = Loadout::pool().find(|&skill| !full.holds(skill));
            }
        }
        let spare = Loadout::pool().find(|&skill| !full.holds(skill)).unwrap();
        assert!(!full.fits(&tuning, &attrs));
        assert!(!bar_load(&full, Some(spare), &attrs, &tuning).1 && !bar_load(&full, None, &attrs, &tuning).1, "more than the Repertoire carries");
        assert_eq!((load(3.0), load(2.5)), ("3".to_string(), "2.5".to_string()));
    }
}
