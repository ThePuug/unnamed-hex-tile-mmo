//! The character panel's mounts tab: a column to the first mount and one to the
//! second, each with the key that rides it, the one the player has with it, and
//! under that every mount it has unlocked for that place, worked from the numpad.
//! And the two it has with it, smaller than a skill, by the action bar.

use bevy::prelude::*;

use common::{mount::Kind, settings::Setting};
use common_bevy::{
    components::{behaviour::PlayerControlled, resources::CombatState, status::Status, Actor, Air, AirTime, Mounts},
    message::{Do, Event, Try},
    settings::Settings,
};

use crate::plugins::{lettering::GOLD, stone::{framed, Edge, Stone}};
use crate::systems::{
    action_bar::{SlotEdge, SlotVeil, GREYED},
    character_panel::{CharacterPanelState, PanelTab, TabContent},
    equipment_panel::{CELL, CURSOR_ROW, OTHER_ROW, UNWORN},
    gathering::ENTRY_KEYS,
    input::KEYCODE_JUMP,
    keycap::{corner_keycap, hint_row, Hint},
    mount::KEYCODE_MOUNT,
};

const EQUIPPED: Color = Color::srgb(0.85, 0.65, 0.13);
const PALE: Color = Color::srgb(0.6, 0.6, 0.6);
const COLUMN: f32 = 330.0;
const HELD: f32 = 104.0;

/// The place of a mount: the first, or the second.
#[derive(Clone, Copy, Component, Debug, PartialEq, Eq)]
pub enum Place {
    First,
    Second,
}

impl Place {
    /// The mount in it under `status`. Unbuilt: any first mount but the horse.
    fn holds(self, status: &Status) -> Kind {
        match self {
            Place::First => Kind::Horse,
            Place::Second => status.second,
        }
    }

    fn of(kind: Kind) -> Place {
        if kind.is_second() { Place::Second } else { Place::First }
    }
}

/// The picture of the mount in a place, and the mount it shows.
#[derive(Component)]
pub struct Held {
    place: Place,
    shown: Option<Kind>,
}

/// Where the mounts unlocked for a place are listed.
#[derive(Component)]
pub struct Unlocked(Place);

/// A mount's cell, and the line beside it that says how it goes.
#[derive(Component)]
pub struct Cell(Kind);
#[derive(Component)]
pub struct Goes(Kind);

/// Where a mount's icon is: a picture of its model, as an item's is.
fn icon(kind: Kind) -> &'static str {
    match kind {
        Kind::Horse => "icons/horse.png",
        Kind::Glider => "icons/glider-0.png",
        Kind::Skis => "icons/skis.png",
    }
}

/// How a mount goes, in a line, as the settings have it.
fn goes(kind: Kind, settings: &Settings) -> String {
    let ride = kind.ride();
    let speed = if ride.momentum.is_some() { "Up to " } else { "" };
    let read = |setting: Setting| settings.get(setting);
    format!("{speed}{}% speed, {}% turn", read(ride.pace), read(ride.turn))
}

/// The mounts of `unlocked` in the order the digits take them: the first
/// place's, then the second's.
fn listed(unlocked: &Mounts) -> Vec<Kind> {
    let of = |place: Place| unlocked.0.iter().copied().filter(move |&kind| Place::of(kind) == place);
    of(Place::First).chain(of(Place::Second)).collect()
}

fn column(gap: f32) -> Node {
    Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(gap), ..default() }
}

fn square(size: f32) -> (Node, BackgroundColor, BorderColor) {
    let node = Node {
        width: Val::Px(size),
        height: Val::Px(size),
        flex_shrink: 0.0,
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        border: UiRect::all(Val::Px(2.)),
        border_radius: BorderRadius::all(Val::Px(4.)),
        ..default()
    };
    (node, BackgroundColor(OTHER_ROW), BorderColor::all(UNWORN))
}

/// Spawns the tab's content under `content`, hidden until the tab is chosen.
pub fn spawn_tab(commands: &mut Commands, content: Entity) {
    commands
        .spawn((TabContent(PanelTab::Mounts), Node { display: Display::None, column_gap: Val::Px(24.), ..default() }, ChildOf(content)))
        .with_children(|tab| {
            for (place, name, key, does) in [
                (Place::First, "First mount", crate::cap!(KEYCODE_MOUNT), "from the ground"),
                (Place::Second, "Second mount", crate::cap!(KEYCODE_JUMP), "in the air"),
            ] {
                tab.spawn(Node { width: Val::Px(COLUMN), ..column(10.) }).with_children(|at| {
                    hint_row(at, Some(name), &[Hint::key(key, does)]);
                    at.spawn(square(HELD)).insert(BorderColor::all(EQUIPPED)).with_children(|cell| {
                        cell.spawn((Held { place, shown: None }, ImageNode::default(), Node { width: Val::Px(HELD - 8.), height: Val::Px(HELD - 8.), ..default() }));
                    });
                    at.spawn((Unlocked(place), column(6.)));
                });
            }
        });
}

/// The mounts by the action bar.
#[derive(Component)]
pub struct Beside;

/// Side of a mount's picture there, in px: under a skill's.
const SMALL: f32 = 56.0;
/// How much of its ground a mount leaves about it there, in px.
const AIR: f32 = 3.0;
/// Room between the bar and the mounts, and between the two, in px.
const APART: f32 = 42.0;
const BETWEEN: f32 = 8.0;

/// Spawns the two mounts past the right end of `bar`, on its row, each in a slot
/// with its key, and takes no room in it.
pub fn spawn_beside(bar: &mut ChildSpawnerCommands) {
    let place = Node {
        position_type: PositionType::Absolute,
        left: Val::Percent(100.),
        top: Val::Px(0.),
        bottom: Val::Px(0.),
        margin: UiRect::left(Val::Px(APART)),
        align_items: AlignItems::Center,
        column_gap: Val::Px(BETWEEN),
        ..default()
    };
    let (whole, inset) = framed(SMALL);
    let within = |inset: f32| Node { position_type: PositionType::Absolute, top: Val::Px(inset), left: Val::Px(inset), width: Val::Px(whole - 2.0 * inset), height: Val::Px(whole - 2.0 * inset), ..default() };
    bar.spawn((Beside, place, Visibility::Hidden)).with_children(|row| {
        for (place, key) in [(Place::First, crate::cap!(KEYCODE_MOUNT)), (Place::Second, crate::cap!(KEYCODE_JUMP))] {
            row.spawn(Node { width: Val::Px(whole), height: Val::Px(whole), flex_shrink: 0., ..default() }).with_children(|slot| {
                slot.spawn((within(inset), Stone::Ground(None)));
                slot.spawn((Held { place, shown: None }, ImageNode::default(), within(inset + AIR)));
                slot.spawn((within(inset), BackgroundColor(Color::NONE), SlotVeil));
                slot.spawn((within(0.), Stone::Frame(Edge::Plain), SlotEdge));
                corner_keycap(slot, key);
            });
        }
    });
}

/// How a mount by the bar is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shade {
    /// Its key does nothing here
    Dim,
    Plain,
    Ridden,
}

/// How the mount of `place` is drawn: ridden, or as its key would have the
/// player on it, the first's on the ground and out of a fight and the second's
/// off the ground alone and not too soon after a hit (`movement::press`, `server::systems::mount`).
fn shade(place: Place, status: &Status, air: Air, fights: bool) -> Shade {
    let kind = place.holds(status);
    let ridden = status.mounted == Some(kind) || kind == Kind::Glider && air == Air::Gliding;
    let acts = match place {
        Place::First => !air.airborne() && !fights,
        Place::Second => matches!(air, Air::Rising(_) | Air::Falling(_)) && !status.is_shaken(),
    };
    match (ridden, acts) {
        (true, _) => Shade::Ridden,
        (false, true) => Shade::Plain,
        (false, false) => Shade::Dim,
    }
}

/// Shows the mounts by the bar while the player has a character, and shades
/// each: its stone gold as it is ridden, and dark and grey until its key would
/// have the player on it.
pub fn update_beside(
    asset_server: Res<AssetServer>,
    player: Query<(&Status, &AirTime, Option<&CombatState>), (With<Actor>, With<PlayerControlled>, With<Mounts>)>,
    beside: Single<(&mut Visibility, &Children), With<Beside>>,
    slots: Query<&Children, Without<Beside>>,
    mut held: Query<(&mut Held, &mut ImageNode)>,
    mut veils: Query<&mut BackgroundColor, With<SlotVeil>>,
    mut edges: Query<&mut Stone, With<SlotEdge>>,
) {
    let player = player.single().ok();
    let (mut visibility, row) = beside.into_inner();
    visibility.set_if_neq(if player.is_some() { Visibility::Inherited } else { Visibility::Hidden });
    let Some((status, air, combat)) = player else { return };
    for slot in row.iter() {
        let Ok(parts) = slots.get(slot) else { continue };
        let (mut stone, mut over) = (Edge::Plain, Color::NONE);
        for part in parts.iter() {
            if let Ok((mut held, mut image)) = held.get_mut(part) {
                show(&mut held, &mut image, status, &asset_server);
                let shade = shade(held.place, status, air.step, combat.is_some_and(|combat| combat.in_combat));
                let (tint, veil) = if shade == Shade::Dim { GREYED } else { (Color::WHITE, Color::NONE) };
                if image.color != tint {
                    image.color = tint;
                }
                over = veil;
                stone = if shade == Shade::Ridden { Edge::Of(GOLD) } else { Edge::Plain };
            }
            if let Ok(mut veil) = veils.get_mut(part) {
                veil.set_if_neq(BackgroundColor(over));
            }
            if let Ok(mut edge) = edges.get_mut(part) {
                edge.set_if_neq(Stone::Frame(stone));
            }
        }
    }
}

/// Has a picture show the mount in its place under `status`.
fn show(held: &mut Mut<Held>, image: &mut Mut<ImageNode>, status: &Status, asset_server: &AssetServer) {
    let kind = held.place.holds(status);
    if held.shown != Some(kind) {
        held.shown = Some(kind);
        image.image = asset_server.load(icon(kind));
    }
}

/// Takes what the server says the player has unlocked.
pub fn do_mounts(mut reader: MessageReader<Do>, mut commands: Commands) {
    for message in reader.read() {
        let Event::Mounts { ent, mounts } = &message.event else { continue };
        if let Ok(mut player) = commands.get_entity(*ent) {
            player.insert(mounts.clone());
        }
    }
}

/// Lists the mounts unlocked again whenever they change.
pub fn list(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    player: Query<&Mounts, (With<Actor>, With<PlayerControlled>, Changed<Mounts>)>,
    lists: Query<(Entity, &Unlocked)>,
) {
    let Ok(unlocked) = player.single() else { return };
    let text = |size: f32| TextFont { font_size: FontSize::Px(size), ..default() };
    for (list, place) in &lists {
        commands.entity(list).despawn_related::<Children>();
        commands.entity(list).with_children(|rows| {
            for (kind, cap) in listed(unlocked).into_iter().zip(crate::caps!(ENTRY_KEYS)).filter(|&(kind, _)| Place::of(kind) == place.0) {
                rows.spawn(Node { align_items: AlignItems::Center, column_gap: Val::Px(10.), ..default() }).with_children(|row| {
                    row.spawn((Cell(kind), square(CELL))).with_children(|cell| {
                        cell.spawn((ImageNode::new(asset_server.load(icon(kind))), Node { width: Val::Px(CELL - 8.), height: Val::Px(CELL - 8.), ..default() }));
                        corner_keycap(cell, cap);
                    });
                    row.spawn(column(2.)).with_children(|says| {
                        says.spawn((Text::new(kind.name()), text(15.)));
                        says.spawn((Goes(kind), Text::default(), text(12.), TextColor(PALE)));
                        says.spawn((Text::new(kind.says()), text(12.), TextColor(PALE)));
                    });
                });
            }
        });
    }
}

/// While the tab shows, a digit takes the mount of its cell as the second. The
/// server refuses it in a fight, and while the one it is to replace is ridden.
pub fn handle_numpad(
    mut keys: crate::systems::help::Keys,
    state: Res<CharacterPanelState>,
    player: Query<(Entity, &Status, &Mounts), (With<Actor>, With<PlayerControlled>)>,
    mut writer: MessageWriter<Try>,
) {
    if !state.visible || state.tab != PanelTab::Mounts {
        return;
    }
    let Ok((ent, status, unlocked)) = player.single() else { return };
    let mut keys = keys.of(crate::systems::focus::Panel::Character);
    for (kind, &key) in listed(unlocked).into_iter().zip(&ENTRY_KEYS) {
        if keys.pressed(key, "Take this mount with you") && kind.is_second() && kind != status.second {
            writer.write(Try { event: Event::Second { ent, kind } });
        }
    }
}

/// Shows the mount in each place, marks its cell, and says how each goes.
pub fn update(
    state: Res<CharacterPanelState>,
    settings: Res<Settings>,
    asset_server: Res<AssetServer>,
    player: Query<&Status, (With<Actor>, With<PlayerControlled>)>,
    mut held: Query<(&mut Held, &mut ImageNode)>,
    mut cells: Query<(&Cell, &mut BackgroundColor, &mut BorderColor)>,
    mut lines: Query<(&Goes, &mut Text)>,
) {
    if !state.visible || state.tab != PanelTab::Mounts {
        return;
    }
    let Ok(status) = player.single() else { return };
    for (mut held, mut image) in &mut held {
        show(&mut held, &mut image, status, &asset_server);
    }
    for (cell, mut background, mut border) in &mut cells {
        let with = Place::of(cell.0).holds(status) == cell.0;
        background.set_if_neq(BackgroundColor(if with { CURSOR_ROW } else { OTHER_ROW }));
        border.set_if_neq(BorderColor::all(if with { EQUIPPED } else { UNWORN }));
    }
    for (of, mut text) in &mut lines {
        text.set_if_neq(Text::new(goes(of.0, &settings)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    /// A mount is lit where its key would have the player on it: the first on
    /// the ground, the second off it, and whichever it rides.
    #[test]
    fn a_mount_is_lit_where_its_key_acts() {
        let shades = |status: Status, air: Air, fights: bool| [Place::First, Place::Second].map(|place| shade(place, &status, air, fights));
        let skis = Status { second: Kind::Skis, ..default() };
        assert_eq!(shades(skis, Air::Grounded, false), [Shade::Plain, Shade::Dim]);
        assert_eq!(shades(skis, Air::Falling(80), false), [Shade::Dim, Shade::Plain]);
        assert_eq!(shades(skis, Air::Grounded, true), [Shade::Dim, Shade::Dim]);
        let mut struck = skis;
        struck.shake(1.0);
        assert_eq!(shades(struck, Air::Falling(80), true), [Shade::Dim, Shade::Dim], "struck, none is got on for a while");
        assert_eq!(shades(Status { mounted: Some(Kind::Skis), ..skis }, Air::Grounded, false), [Shade::Plain, Shade::Ridden]);
        assert_eq!(shades(Status::default(), Air::Gliding, false), [Shade::Dim, Shade::Ridden]);
    }

    /// Each place lists what is unlocked for it and nothing else, and marks
    /// the one its player has with it.
    #[test]
    fn a_place_lists_what_is_unlocked_for_it() {
        let cells = |mounts: Mounts, second: Kind| {
            let mut app = App::new();
            app.add_plugins((MinimalPlugins, AssetPlugin::default())).init_asset::<Image>().init_resource::<Settings>();
            app.insert_resource(CharacterPanelState { visible: true, tab: PanelTab::Mounts, ..default() });
            let world = app.world_mut();
            world.spawn((Actor, PlayerControlled, Status { second, ..default() }, mounts));
            let places = [Place::First, Place::Second].map(|place| world.spawn((Unlocked(place), Node::default())).id());
            world.run_system_once(list).unwrap();
            world.run_system_once(update).unwrap();
            let mut found = world.query::<(&Cell, &BorderColor, &ChildOf)>();
            let rows: Vec<(Kind, bool, Entity)> = found.iter(world).map(|(cell, border, row)| (cell.0, *border == BorderColor::all(EQUIPPED), row.parent())).collect();
            places.map(|place| rows.iter().filter(|(.., row)| world.get::<ChildOf>(*row).unwrap().parent() == place).map(|&(kind, with, _)| (kind, with)).collect::<Vec<_>>())
        };
        assert_eq!(cells(Mounts::default(), Kind::Glider), [vec![(Kind::Horse, true)], vec![(Kind::Glider, true)]], "no word of the skis");
        assert_eq!(cells(Mounts(Kind::ALL.to_vec()), Kind::Skis), [vec![(Kind::Horse, true)], vec![(Kind::Glider, false), (Kind::Skis, true)]]);
    }
}
