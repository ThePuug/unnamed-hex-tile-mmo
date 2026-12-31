//! The character panel's mounts tab: the first mount and the second, each with
//! the key that rides it, and below them every mount there is, worked from the
//! numpad.

use bevy::prelude::*;

use common::{mount::Kind, settings::Setting};
use common_bevy::{
    components::{behaviour::PlayerControlled, status::Status, Actor},
    message::{Event, Try},
    settings::Settings,
};

use crate::systems::{
    character_panel::{CharacterPanelState, PanelTab, TabContent},
    equipment_panel::{CURSOR_ROW, OTHER_ROW, UNWORN},
    gathering::ENTRY_KEYS,
    input::KEYCODE_JUMP,
    keycap::{hint_row, keycap, Hint},
    mount::KEYCODE_MOUNT,
};

const FONT: &str = "fonts/IosevkaNerdFont-Regular.ttf";
const EQUIPPED: Color = Color::srgb(0.85, 0.65, 0.13);
const PALE: Color = Color::srgb(0.6, 0.6, 0.6);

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
}

/// The sign of the mount in a place.
#[derive(Component)]
pub struct PlaceSign(Place);

/// A mount's row, and the line of it that says how it goes.
#[derive(Component)]
pub struct Row(Kind);
#[derive(Component)]
pub struct Goes(Kind);

/// A mount's sign in the glyph font.
fn sign(kind: Kind) -> &'static str {
    match kind {
        Kind::Horse => "\u{f15bf}",
        Kind::Glider => "\u{f1985}",
        Kind::Skis => "\u{f1304}",
    }
}

/// How a mount goes, in a line, as the settings have it.
fn goes(kind: Kind, settings: &Settings) -> String {
    let ride = kind.ride();
    let read = |setting: Setting| settings.get(setting);
    let speed = if ride.momentum.is_some() { "Up to " } else { "" };
    format!("{speed}{}% of your run, {}% of your turn", read(ride.pace), read(ride.turn))
}

/// Spawns the tab's content under `content`, hidden until the tab is chosen.
pub fn spawn_tab(commands: &mut Commands, content: Entity, assets: &AssetServer) {
    let glyph = |size: f32| TextFont { font: assets.load(FONT).into(), font_size: FontSize::Px(size), ..default() };
    let text = |size: f32| TextFont { font_size: FontSize::Px(size), ..default() };
    let square = |size: f32| Node {
        width: Val::Px(size),
        height: Val::Px(size),
        flex_shrink: 0.0,
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        ..default()
    };
    let column = |gap: f32| Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(gap), ..default() };
    commands
        .spawn((TabContent(PanelTab::Mounts), Node { display: Display::None, ..column(16.) }, ChildOf(content)))
        .with_children(|tab| {
            tab.spawn(Node { column_gap: Val::Px(24.), ..default() }).with_children(|places| {
                for (place, name, key, does) in [
                    (Place::First, "First", crate::cap!(KEYCODE_MOUNT), "from the ground"),
                    (Place::Second, "Second", crate::cap!(KEYCODE_JUMP), "again, in a jump or a fall"),
                ] {
                    places.spawn(Node { column_gap: Val::Px(10.), align_items: AlignItems::Center, ..default() }).with_children(|at| {
                        at.spawn((
                            Node { border: UiRect::all(Val::Px(2.)), border_radius: BorderRadius::all(Val::Px(4.)), ..square(72.) },
                            BackgroundColor(OTHER_ROW),
                            BorderColor::all(EQUIPPED),
                        ))
                        .with_children(|cell| {
                            cell.spawn((PlaceSign(place), Text::default(), glyph(44.)));
                        });
                        at.spawn(column(4.)).with_children(|says| {
                            says.spawn((Text::new(name), text(16.)));
                            hint_row(says, None, &[Hint::key(key, does)]);
                        });
                    });
                }
            });

            tab.spawn(column(4.)).with_children(|rows| {
                hint_row(rows, Some("Mounts"), &[Hint::range(&crate::caps!(ENTRY_KEYS)[..Kind::ALL.len()], "take it with you")]);
                for (kind, cap) in Kind::ALL.into_iter().zip(crate::caps!(ENTRY_KEYS)) {
                    rows.spawn((
                        Row(kind),
                        Node {
                            align_items: AlignItems::Center,
                            column_gap: Val::Px(12.),
                            padding: UiRect::all(Val::Px(8.)),
                            border: UiRect::all(Val::Px(2.)),
                            border_radius: BorderRadius::all(Val::Px(4.)),
                            ..default()
                        },
                        BackgroundColor(OTHER_ROW),
                        BorderColor::all(UNWORN),
                    ))
                    .with_children(|row| {
                        keycap(row, cap);
                        row.spawn(square(44.)).with_children(|cell| {
                            cell.spawn((Text::new(sign(kind)), glyph(32.)));
                        });
                        row.spawn(column(2.)).with_children(|says| {
                            says.spawn((Text::new(kind.name()), text(16.)));
                            says.spawn((Text::new(kind.says()), text(13.), TextColor(PALE)));
                            says.spawn((Goes(kind), Text::default(), text(13.), TextColor(PALE)));
                        });
                    });
                }
            });
        });
}

/// While the tab shows, a digit takes the mount of its row as the second. The
/// server refuses it while the one it is to replace is ridden.
pub fn handle_numpad(
    mut keys: crate::systems::help::Keys,
    state: Res<CharacterPanelState>,
    player: Query<(Entity, &Status), (With<Actor>, With<PlayerControlled>)>,
    mut writer: MessageWriter<Try>,
) {
    if !state.visible || state.tab != PanelTab::Mounts {
        return;
    }
    let Ok((ent, status)) = player.single() else { return };
    let mut keys = keys.of(crate::systems::focus::Panel::Character);
    for (kind, &key) in Kind::ALL.into_iter().zip(&ENTRY_KEYS) {
        if keys.pressed(key, "Take the mount of this row with you") && kind.is_second() && kind != status.second {
            writer.write(Try { event: Event::Second { ent, kind } });
        }
    }
}

/// Shows the mount in each place, marks those rows, and says how each goes.
pub fn update(
    state: Res<CharacterPanelState>,
    settings: Res<Settings>,
    player: Query<&Status, (With<Actor>, With<PlayerControlled>)>,
    mut rows: Query<(&Row, &mut BackgroundColor, &mut BorderColor)>,
    mut signs: Query<(&PlaceSign, &mut Text), Without<Goes>>,
    mut lines: Query<(&Goes, &mut Text), Without<PlaceSign>>,
) {
    if !state.visible || state.tab != PanelTab::Mounts {
        return;
    }
    let Ok(status) = player.single() else { return };
    for (of, mut text) in &mut signs {
        text.set_if_neq(Text::new(sign(of.0.holds(status))));
    }
    for (row, mut background, mut border) in &mut rows {
        let with = [Place::First, Place::Second].iter().any(|place| place.holds(status) == row.0);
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

    /// The tab shows what its player has with it, by the mount's own sign.
    #[test]
    fn the_second_mount_is_shown() {
        let mut world = World::new();
        world.insert_resource(CharacterPanelState { visible: true, tab: PanelTab::Mounts, ..default() });
        world.init_resource::<Settings>();
        world.spawn((Actor, PlayerControlled, Status { second: Kind::Skis, ..default() }));
        let shown = world.spawn((PlaceSign(Place::Second), Text::default())).id();
        let rows = Kind::ALL.map(|kind| world.spawn((Row(kind), BackgroundColor::default(), BorderColor::default())).id());
        world.run_system_once(update).unwrap();
        assert_eq!(world.get::<Text>(shown).unwrap().0, sign(Kind::Skis));
        assert_eq!(rows.map(|row| world.get::<BorderColor>(row) == Some(&BorderColor::all(EQUIPPED))), [true, false, true]);
    }
}
