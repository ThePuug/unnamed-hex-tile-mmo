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
    plugins::{
        lettering::{heading, number, CREAM, GOLD, INK, LESSER},
        stone::{framed, row as plate, stage, Edge, Stone, FADED, ON_CHOSEN},
    },
    systems::{
        action_bar::{icon_path, slot_frame, SlotEdge, SlotIcon, SlotKeybind, KEYS},
        character_panel::{CharacterPanelState, PanelTab, TabContent, WANTING},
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
/// What a skill is drawn through that the digits do not pick from now, or that is
/// more than its holder carries
const DIM: Color = Color::srgb(0.5, 0.5, 0.5);
/// The stone of a skill that is not on the bar
const OFF_BAR: Color = Color::srgb(0.3, 0.28, 0.24);
/// The card of the skill picked, in px: as tall as the bar beside it
const CARD_PX: Vec2 = Vec2::new(340.0, 196.0);
/// Side of the picture in one of the bar's slots in the tab, and the room
/// between them
const SLOT_PX: f32 = 62.0;
const SLOT_GAP_PX: f32 = 8.0;
/// That of a row's, and the width of its tile: the slot over its name
const POOL_PX: f32 = 46.0;
const TILE_PX: f32 = 85.0;
const KIND_PX: f32 = 88.0;
const NAME_FONT: f32 = 14.0;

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

/// A row's skill's slot, in its tile.
#[derive(Component)]
pub struct PoolSlot;

/// The card of the skill picked, shown while one is.
#[derive(Component)]
pub struct SkillCard;

/// What a text of the card says of the skill picked.
#[derive(Clone, Copy, Component)]
pub enum Said {
    Name,
    Load,
    Endurance,
    Activation,
    Recharge,
    Kind,
    Does,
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

fn words(size: f32, colour: Color) -> impl Bundle {
    (Text::default(), TextFont { font_size: FontSize::Px(size), ..default() }, TextColor(colour))
}

/// The tile of `entry` under `parent`: its skill's slot, the digit that
/// picks it in the corner, over its name.
fn pool_tile(parent: &mut ChildSpawnerCommands, entry: PoolEntry, asset_server: &AssetServer) {
    let skill = row(entry.row)[entry.column];
    parent
        .spawn((entry, plate(Node { width: Val::Px(TILE_PX), padding: UiRect::axes(Val::Px(0.), Val::Px(4.)), flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: Val::Px(3.), ..default() }, false)))
        .with_children(|tile| {
            slot_frame(tile, crate::caps!(ENTRY_KEYS)[entry.column], Some(asset_server.load(icon_path(skill))), POOL_PX, true).insert((entry, PoolSlot));
            tile.spawn((
                entry,
                Text::new(name(skill)),
                TextFont { font_size: FontSize::Px(NAME_FONT), ..default() },
                bevy::text::LineHeight::RelativeToFont(1.0),
                TextColor(INK),
                TextLayout::justify(Justify::Center),
            ));
        });
}

/// One of a skill's costs under `parent`: its number over what it is of.
fn cost(parent: &mut ChildSpawnerCommands, said: Said, of: &str) {
    parent.spawn(Node { flex_direction: FlexDirection::Column, ..default() }).with_children(|cost| {
        cost.spawn((said, Text::default(), number(20.0), TextColor(CREAM)));
        cost.spawn((Text::new(of), TextFont { font_size: FontSize::Px(14.0), ..default() }, TextColor(LESSER)));
    });
}

/// The card under `parent`, hidden until a skill is picked: its name and kind, what
/// it costs, and what it does.
fn spawn_card(parent: &mut ChildSpawnerCommands) {
    let fill = Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() };
    parent.spawn((SkillCard, Visibility::Hidden, stage(Node { width: Val::Px(CARD_PX.x), height: Val::Px(CARD_PX.y), flex_shrink: 0.0, ..default() }))).with_children(|card| {
        card.spawn((fill.clone(), BackgroundColor(INK.with_alpha(0.5))));
        card.spawn(Node { padding: UiRect::axes(Val::Px(16.0), Val::Px(11.0)), flex_direction: FlexDirection::Column, row_gap: Val::Px(6.0), overflow: Overflow::clip(), ..fill }).with_children(|card| {
            card.spawn(Node { justify_content: JustifyContent::SpaceBetween, align_items: AlignItems::Baseline, ..default() }).with_children(|title| {
                title.spawn((Said::Name, Text::default(), heading(23.0), TextColor(CREAM)));
                title.spawn((Said::Kind, words(16.0, LESSER)));
            });
            card.spawn(Node { justify_content: JustifyContent::SpaceBetween, ..default() }).with_children(|costs| {
                cost(costs, Said::Load, "load");
                cost(costs, Said::Endurance, "endurance");
                cost(costs, Said::Activation, "to activate");
                cost(costs, Said::Recharge, "to recharge");
            });
            card.spawn((Said::Does, words(16.0, CREAM)));
        });
    });
}

/// Spawns the tab's content under `content`, hidden until the tab is chosen.
pub fn spawn_tab(commands: &mut Commands, content: Entity, asset_server: &AssetServer) {
    commands
        .spawn((
            TabContent(PanelTab::Skills),
            Node { display: Display::None, flex_direction: FlexDirection::Column, row_gap: Val::Px(8.), ..default() },
            ChildOf(content),
        ))
        .with_children(|tab| {
            hint_row(tab, None, &[
                Hint::key(crate::cap!(KEYCODE_NEXT_ROW), "next row"),
                Hint::range(&crate::caps!(ENTRY_KEYS), "pick"),
                Hint::range(&crate::caps!(KEYS), "put it on, or take it off"),
            ]);
            // The bar, and beside it what the skill picked is
            tab.spawn(Node { column_gap: Val::Px(20.), height: Val::Px(CARD_PX.y), justify_content: JustifyContent::SpaceBetween, margin: UiRect::vertical(Val::Px(6.)), ..default() }).with_children(|top| {
                top.spawn(Node { flex_direction: FlexDirection::Column, justify_content: JustifyContent::SpaceBetween, ..default() }).with_children(|bar| {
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
                    bar.spawn((BarLoad, words(17.0, INK)));
                });
                spawn_card(top);
            });
            tab.spawn(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(1.), ..default() }).with_children(|rows| {
                for (at, kind) in ROWS.into_iter().enumerate() {
                    rows.spawn(Node::default()).with_children(|line| {
                        line.spawn((Text::new(kind_name(kind)), heading(19.0), TextColor(INK), Node { width: Val::Px(KIND_PX), margin: UiRect::top(Val::Px(16.)), ..default() }));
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
    entries: Query<(&PoolEntry, &Children), With<PoolSlot>>,
    mut tiles: Query<(&PoolEntry, &mut Stone), (With<Node>, Without<SlotEdge>, Without<PoolSlot>)>,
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
        let tint = if state.picked == Some(skill) { ON_CHOSEN } else if entry.row == state.skill_row { INK } else { FADED };
        color.set_if_neq(TextColor(tint));
    }
    for (entry, mut stone) in &mut tiles {
        let picked = state.picked == Some(row(entry.row)[entry.column]);
        stone.set_if_neq(Stone::Plate(if picked { crate::plugins::stone::CHOSEN } else { Color::NONE }));
    }
}

/// Shows the card of the skill picked; with none picked, no card. Under
/// the bar, its load against the Repertoire, red where that is more than it
/// carries, or would be with the skill picked on an empty key, or while the
/// player fights, when the bar stays as it is.
#[allow(clippy::too_many_arguments)]
pub fn update_card(
    state: Res<CharacterPanelState>,
    tuning: Res<Tuning>,
    player: Query<(Option<&Loadout>, Option<&ActorAttributes>, Option<&CombatState>), With<Viewed>>,
    mut card: Query<&mut Visibility, With<SkillCard>>,
    mut texts: Query<(&Said, &mut Text), Without<BarLoad>>,
    mut carried: Query<(&mut Text, &mut TextColor), With<BarLoad>>,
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
            (_, None) => String::new(),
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
        let (load, fits) = bar_load(held, state.picked, &attrs, &tuning);
        let now = if fighting { format!("Load {load}, and no change in combat") } else { format!("Load {load} of your Repertoire") };
        if text.0 != now {
            text.0 = now;
        }
        color.set_if_neq(TextColor(if fits && !fighting { INK } else { WANTING }));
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
