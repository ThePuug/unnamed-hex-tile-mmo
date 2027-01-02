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

use crate::plugins::{lettering::{heading, GOLD, INK}, stone::{framed, stage, Edge, Stone}};
use crate::systems::{
    action_bar::{SlotEdge, SlotVeil, GREYED},
    character_panel::{CharacterPanelState, PanelTab, TabContent},
    cell::{holding, Holds, Marks, CELL},
    gathering::ENTRY_KEYS,
    input::KEYCODE_JUMP,
    keycap::{corner_keycap, hint_row, Hint},
    mount::KEYCODE_MOUNT,
};

const COLUMN: f32 = 333.0;
const HELD: f32 = 150.0;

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

/// Spawns the tab's content under `content`, hidden until the tab is chosen.
pub fn spawn_tab(commands: &mut Commands, content: Entity) {
    commands
        .spawn((TabContent(PanelTab::Mounts), Node { display: Display::None, column_gap: Val::Px(20.), ..default() }, ChildOf(content)))
        .with_children(|tab| {
            for (place, name, key, does) in [
                (Place::First, "First mount", crate::cap!(KEYCODE_MOUNT), "from the ground"),
                (Place::Second, "Second mount", crate::cap!(KEYCODE_JUMP), "in the air"),
            ] {
                tab.spawn(Node { width: Val::Px(COLUMN), ..column(12.) }).with_children(|at| {
                    at.spawn(Node { align_items: AlignItems::Center, column_gap: Val::Px(12.), ..default() }).with_children(|title| {
                        title.spawn((Text::new(name), heading(21.), TextColor(INK)));
                        hint_row(title, None, &[Hint::key(key, does)]);
                    });
                    at.spawn(stage(Node { width: Val::Px(COLUMN), height: Val::Px(HELD), justify_content: JustifyContent::Center, ..default() }))
                        .with_child((Held { place, shown: None }, ImageNode::default(), Node { width: Val::Px(HELD), height: Val::Px(HELD), ..default() }));
                    at.spawn((Unlocked(place), column(10.)));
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

/// What the tab lists of `unlocked`: each mount, whether it is the one a player under
/// `status` has with it, and how it goes.
fn told(unlocked: &Mounts, status: &Status, settings: &Settings) -> Vec<(Kind, bool, String)> {
    listed(unlocked).into_iter().map(|kind| (kind, Place::of(kind).holds(status) == kind, goes(kind, settings))).collect()
}

/// Lists the mounts unlocked, each with how it goes, again whenever any of that or
/// the one the player has with it changes.
pub fn list(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    settings: Res<Settings>,
    player: Query<(&Mounts, &Status), (With<Actor>, With<PlayerControlled>)>,
    lists: Query<(Entity, &Unlocked)>,
    mut shown: Local<Option<Vec<(Kind, bool, String)>>>,
) {
    let Ok((unlocked, status)) = player.single() else { return };
    let now = told(unlocked, status, &settings);
    if shown.as_ref() == Some(&now) {
        return;
    }
    let text = |says: String, size: f32| (Text::new(says), TextFont { font_size: FontSize::Px(size), ..default() }, TextColor(INK));
    for (list, place) in &lists {
        commands.entity(list).despawn_related::<Children>();
        commands.entity(list).with_children(|rows| {
            for (&(kind, with, ref goes), cap) in now.iter().zip(crate::caps!(ENTRY_KEYS)).filter(|((kind, ..), _)| Place::of(*kind) == place.0) {
                rows.spawn(Node { align_items: AlignItems::Center, column_gap: Val::Px(14.), ..default() }).with_children(|row| {
                    holding(row, CELL, Some(Holds::plain(asset_server.load(icon(kind)))), Marks { key: Some(cap), worn: with, ..default() });
                    row.spawn(Node { flex_shrink: 1.0, ..column(2.) }).with_children(|says| {
                        says.spawn(text(kind.name().to_string(), 19.));
                        says.spawn(text(goes.clone(), 16.));
                        says.spawn(text(kind.says().to_string(), 16.));
                    });
                });
            }
        });
    }
    *shown = Some(now);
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

/// Shows the mount in each place.
pub fn update(
    state: Res<CharacterPanelState>,
    asset_server: Res<AssetServer>,
    player: Query<&Status, (With<Actor>, With<PlayerControlled>)>,
    mut held: Query<(&mut Held, &mut ImageNode)>,
) {
    if !state.visible || state.tab != PanelTab::Mounts {
        return;
    }
    let Ok(status) = player.single() else { return };
    for (mut held, mut image) in &mut held {
        show(&mut held, &mut image, status, &asset_server);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            let rows = told(&mounts, &Status { second, ..default() }, &Settings::default());
            [Place::First, Place::Second].map(|place| rows.iter().filter(|(kind, ..)| Place::of(*kind) == place).map(|&(kind, with, _)| (kind, with)).collect::<Vec<_>>())
        };
        assert_eq!(cells(Mounts::default(), Kind::Glider), [vec![(Kind::Horse, true)], vec![(Kind::Glider, true)]], "no word of the skis");
        assert_eq!(cells(Mounts(Kind::ALL.to_vec()), Kind::Skis), [vec![(Kind::Horse, true)], vec![(Kind::Glider, false), (Kind::Skis, true)]]);
    }
}
