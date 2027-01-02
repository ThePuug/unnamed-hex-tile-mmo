//! The choices the shell offers, and the one system that routes the keys
//! among them. The connecting and character screens list theirs at all
//! times; in the world, Esc opens the menu over it. Esc closes whatever is
//! in front (`focus`): each reads it for itself.
//!
//! Every screen is worked from the keyboard alone: Up and Down pick,
//! Enter chooses.

use bevy::prelude::*;

use common_bevy::{components::{behaviour::PlayerControlled, Actor}, message::Try};

use super::{creator::Creator, credits::CreditsPanel, Stage};
use crate::{
    network::Route,
    plugins::{
        lettering::heading,
        settings::{self, AudioSettings, SettingsPanel, VideoSettings},
    },
    systems::{closeup::Said, focus::Panel, text_box::TextBox, typing::Typed},
};

/// A choice a screen lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choice {
    /// At once, whatever is under way.
    Connect(Route),
    Play,
    Appearance,
    Resume,
    Settings,
    Credits,
    CharacterSelect,
    Quit,
}

impl Choice {
    fn label(self) -> &'static str {
        match self {
            #[cfg(feature = "admin")]
            Choice::Connect(Route::Local) => "Connect locally",
            Choice::Connect(_) if cfg!(feature = "admin") => "Connect through login",
            Choice::Connect(_) => "Retry now",
            Choice::Play => "Play",
            Choice::Appearance => "Appearance",
            Choice::Resume => "Resume",
            Choice::Settings => "Settings",
            Choice::Credits => "Credits",
            Choice::CharacterSelect => "Disconnect",
            Choice::Quit => "Quit",
        }
    }

    /// What a stage offers, in order.
    fn offered(stage: Stage) -> &'static [Choice] {
        match stage {
            #[cfg(not(feature = "admin"))]
            Stage::Connecting => &[Choice::Connect(Route::Login), Choice::Settings, Choice::Quit],
            #[cfg(feature = "admin")]
            Stage::Connecting => &[Choice::Connect(Route::Local), Choice::Connect(Route::Login), Choice::Settings, Choice::Quit],
            Stage::CharacterSelect => &[Choice::Play, Choice::Appearance, Choice::Settings, Choice::Credits, Choice::Quit],
            Stage::Loading => &[],
            Stage::Playing => &[Choice::Resume, Choice::Settings, Choice::CharacterSelect],
        }
    }
}

/// Whether the in-game menu shows, which choice is picked, and whether it
/// is asking to confirm leaving the world, with Confirm or Cancel picked.
#[derive(Resource, Default)]
pub struct GameMenu {
    pub open: bool,
    row: usize,
    confirming: bool,
    cancel_picked: bool,
}

impl GameMenu {
    pub fn close(&mut self) {
        *self = GameMenu::default();
    }
}

/// Has this frame's keys work whichever of the settings panel, the credits,
/// the creator, the line being typed and the menu is in front, and with none
/// open, open the menu or the line.
#[allow(clippy::too_many_arguments)]
pub fn route_keys(
    mut keys: crate::systems::help::Keys,
    stage: Res<State<Stage>>,
    mut next: ResMut<NextState<Stage>>,
    mut route: ResMut<Route>,
    mut menu: ResMut<GameMenu>,
    mut panel: ResMut<SettingsPanel>,
    mut credits: ResMut<CreditsPanel>,
    mut video: ResMut<VideoSettings>,
    mut audio: ResMut<AudioSettings>,
    (mut writer, mut exit): (MessageWriter<Try>, MessageWriter<AppExit>),
    mut entered: ResMut<super::Entered>,
    (mut creator, mut said): (ResMut<Creator>, ResMut<Said>),
    (mut typed, mut text_box, player): (Typed, ResMut<TextBox>, Query<Entity, (With<Actor>, With<PlayerControlled>)>),
) {
    let speaker = player.single().ok();
    let strokes = typed.strokes(&keys.of(if creator.is_open() { Panel::Creator } else { Panel::Line }));
    if stage.is_changed() {
        menu.close();
    }
    if panel.open {
        settings::navigate(&mut panel, &mut video, &mut audio, &mut keys.of(Panel::Settings));
        return;
    }
    if credits.open {
        const BACK: &str = "Close the credits";
        let mut keys = keys.of(Panel::Credits);
        if keys.pressed(KeyCode::Escape, BACK) | entered_choice(&mut keys, BACK) {
            credits.open = false;
        }
        return;
    }
    if creator.is_open() {
        // A look taken, the next thing is to play
        if Creator::work(&mut creator, &mut keys.of(Panel::Creator), &strokes, &mut said, &mut writer) {
            menu.row = 0;
        }
        return;
    }
    let stage = *stage.get();
    if stage == Stage::Playing && text_box.is_typing() {
        TextBox::work(&mut text_box, &mut keys.of(Panel::Line), &strokes, speaker, &mut writer);
        return;
    }
    if stage == Stage::Playing && !menu.open {
        let mut keys = keys.world();
        TextBox::open(&mut text_box, &mut keys, speaker);
        if keys.pressed(KeyCode::Escape, "Open the menu") {
            menu.open = true;
        }
        return;
    }
    let mut keys = keys.of(Panel::Menu);
    if menu.confirming {
        const PICK: &str = "Choose between leaving and staying";
        if keys.pressed(KeyCode::Escape, "Stay in the world") {
            menu.confirming = false;
        } else if keys.pressed(KeyCode::ArrowUp, PICK) || keys.pressed(KeyCode::ArrowDown, PICK) {
            menu.cancel_picked = !menu.cancel_picked;
        } else if entered_choice(&mut keys, "Do what is chosen") {
            if menu.cancel_picked {
                menu.confirming = false;
            } else {
                super::leave(&mut writer, &mut next, &mut entered);
            }
        }
        return;
    }
    let offered = Choice::offered(stage);
    if offered.is_empty() {
        return;
    }
    let rows = offered.len();
    if stage == Stage::Playing && keys.pressed(KeyCode::Escape, "Close the menu") {
        menu.close();
    } else if keys.pressed(KeyCode::ArrowUp, "Choose the row above") {
        menu.row = (menu.row + rows - 1) % rows;
    } else if keys.pressed(KeyCode::ArrowDown, "Choose the row below") {
        menu.row = (menu.row + 1) % rows;
    } else if entered_choice(&mut keys, "Do what the row says") {
        match offered[menu.row.min(rows - 1)] {
            Choice::Connect(by) => *route = by,
            // A character enters the world with a look and a name its
            // player chose
            Choice::Play => match said.0 {
                Some((_, look, name)) if look.is_none() || name.is_none() => creator.open(look, name),
                _ => super::play(&mut writer, &mut next, &mut entered),
            },
            Choice::Appearance => {
                if let Some((_, look, name)) = said.0 {
                    creator.open(look, name);
                }
            }
            Choice::Resume => menu.close(),
            Choice::Settings => panel.open(),
            Choice::Credits => credits.open = true,
            Choice::CharacterSelect => {
                menu.confirming = true;
                menu.cancel_picked = true;
            }
            Choice::Quit => {
                exit.write(AppExit::Success);
            }
        }
    }
}

/// Whether Enter, either of them, went down to do what `does` says.
fn entered_choice(keys: &mut crate::systems::help::Reader, does: &'static str) -> bool {
    keys.pressed(KeyCode::Enter, does) | keys.pressed(KeyCode::NumpadEnter, does)
}

#[derive(Component)]
pub struct MenuRoot;

#[derive(Component)]
pub struct MenuTitle;

#[derive(Component)]
pub struct MenuRows;

const WIDTH: f32 = 420.0;
const TITLE: Color = Color::srgb(0.85, 0.75, 0.55);
const PICKED: Color = Color::srgb(1.0, 0.9, 0.6);
const PLAIN: Color = Color::srgb(0.75, 0.75, 0.75);

pub fn setup(mut commands: Commands) {
    commands
        .spawn((
            MenuRoot,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Px(WIDTH),
                padding: UiRect::all(Val::Px(20.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(10.0),
                border_radius: BorderRadius::all(Val::Px(8.0)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.08, 0.08, 0.08, 0.95)),
            Visibility::Hidden,
            GlobalZIndex(1900),
        ))
        .with_children(|parent| {
            parent.spawn((
                MenuTitle,
                Text::new(""),
                heading(25.0),
                TextColor(TITLE),
            ));
            parent.spawn((MenuRows, Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(6.0), ..default() }));
        });
}

/// One choice, the mark of the one picked in a column of its own before it.
fn offer(parent: &mut ChildSpawnerCommands, label: &str, picked: bool) {
    let say = |text: &str| (Text::new(text), TextFont { font_size: FontSize::Px(18.0), ..default() }, TextColor(if picked { PICKED } else { PLAIN }));
    parent.spawn(Node::default()).with_children(|row| {
        row.spawn((say(if picked { ">" } else { "" }), Node { width: Val::Px(20.0), ..default() }));
        row.spawn(say(label));
    });
}

/// Shows the choices where the stage wants them — beside the figure on the
/// character screen, under the status while connecting, in the middle of
/// the world — unless another screen of the shell is over them, and
/// redraws them when anything they show changes.
pub fn draw(
    mut commands: Commands,
    stage: Res<State<Stage>>,
    menu: Res<GameMenu>,
    panel: Res<SettingsPanel>,
    credits: Res<CreditsPanel>,
    creator: Res<Creator>,
    mut root: Query<(&mut Visibility, &mut Node), With<MenuRoot>>,
    mut title: Query<&mut Text, With<MenuTitle>>,
    rows: Query<Entity, With<MenuRows>>,
) {
    if !stage.is_changed() && !menu.is_changed() && !panel.is_changed() && !credits.is_changed() && !creator.is_changed() {
        return;
    }
    let stage = *stage.get();
    let in_world = stage == Stage::Playing;
    if let Ok((mut visibility, mut node)) = root.single_mut() {
        let shown = !panel.open && !credits.open && !creator.is_open() && !Choice::offered(stage).is_empty() && (menu.open || !in_world);
        visibility.set_if_neq(if shown { Visibility::Visible } else { Visibility::Hidden });
        let (left, top, margin_left) = match stage {
            Stage::CharacterSelect => (64.0, 45.0, 0.0),
            Stage::Playing => (50.0, 40.0, -WIDTH / 2.0),
            _ => (50.0, 60.0, -WIDTH / 2.0),
        };
        node.left = Val::Percent(left);
        node.top = Val::Percent(top);
        node.margin = UiRect { left: Val::Px(margin_left), ..default() };
    }
    if let Ok(mut title) = title.single_mut() {
        title.0 = if in_world { "Menu".into() } else { String::new() };
    }
    let Ok(rows) = rows.single() else { return };
    commands.entity(rows).despawn_related::<Children>().with_children(|parent| {
        if menu.confirming {
            parent.spawn((
                Text::new("Are you sure you want to return to character select?"),
                TextFont { font_size: FontSize::Px(17.0), ..default() },
                TextColor(PLAIN),
            ));
            for (label, picked) in [("Confirm", !menu.cancel_picked), ("Cancel", menu.cancel_picked)] {
                offer(parent, label, picked);
            }
            return;
        }
        for (i, choice) in Choice::offered(stage).iter().enumerate() {
            let picked = i == menu.row;
            offer(parent, choice.label(), picked);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What it takes, it may take together: two claims on one resource stop
    /// the client on its first frame.
    #[test]
    fn the_keys_can_be_routed() {
        IntoSystem::into_system(route_keys).initialize(&mut World::new());
    }

    /// An app in the world that routes its keys.
    fn playing() -> App {
        use bevy::{input::keyboard::KeyboardInput, state::app::StatesPlugin};
        use crate::{
            plugins::console::DevConsole,
            systems::{building::BuildPanel, character_panel::CharacterPanelState, chart::Reading, drop_panel::DropChoice, gathering::LootWindow, planning::Planning, settlers::{Hailed, Loading}},
        };

        let mut app = App::new();
        app.add_plugins(StatesPlugin).insert_state(Stage::Playing);
        app.init_resource::<ButtonInput<KeyCode>>().init_resource::<crate::systems::help::Help>().init_resource::<bevy::diagnostic::FrameCount>();
        app.init_resource::<DevConsole>().init_resource::<Route>().init_resource::<GameMenu>().init_resource::<SettingsPanel>().init_resource::<CreditsPanel>();
        app.init_resource::<VideoSettings>().init_resource::<AudioSettings>().init_resource::<crate::systems::focus::Focus>().init_resource::<super::super::Entered>();
        app.init_resource::<Creator>().init_resource::<Said>().init_resource::<TextBox>();
        app.add_message::<Try>().add_message::<KeyboardInput>();
        app.init_resource::<CharacterPanelState>().init_resource::<LootWindow>().init_resource::<DropChoice>().init_resource::<BuildPanel>();
        app.init_resource::<Hailed>().init_resource::<Loading>().init_resource::<Reading>().init_resource::<Planning>();
        app.add_systems(PreUpdate, crate::systems::focus::track).add_systems(Update, route_keys);
        app
    }

    /// Escape is the panel's on top while one is open, and opens the menu
    /// only over the bare world.
    #[test]
    fn escape_opens_no_menu_over_a_panel() {
        let mut app = playing();
        app.update();
        let escape = |app: &mut App, open: bool| {
            app.world_mut().resource_mut::<crate::systems::building::BuildPanel>().open = open;
            app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(KeyCode::Escape);
            app.update();
            let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            input.release(KeyCode::Escape);
            input.clear();
            app.world().resource::<GameMenu>().open
        };
        assert!(!escape(&mut app, true), "the build panel is open, and has it");
        assert!(escape(&mut app, false), "nothing is open");
        assert!(!escape(&mut app, false), "and again, it shuts the menu");
    }

    /// What is typed in the world is said by the player's character, though
    /// the camera is an `Actor` too; and with a panel open the numpad types on
    /// the line, and Escape leaves the line alone.
    #[test]
    fn a_line_typed_is_said_by_the_player() {
        use bevy::input::{keyboard::{Key, KeyboardInput}, ButtonState};
        use common_bevy::message::Event;

        let mut app = playing();
        app.world_mut().spawn((Actor, Camera::default()));
        let player = app.world_mut().spawn((Actor, PlayerControlled)).id();
        let press = |app: &mut App, key_code: KeyCode, text: Option<&str>| {
            let logical_key = text.map_or(Key::Enter, |text| Key::Character(text.into()));
            app.world_mut().write_message(KeyboardInput { key_code, logical_key, state: ButtonState::Pressed, text: text.map(Into::into), repeat: false, window: Entity::PLACEHOLDER });
            app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(key_code);
            app.update();
            let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            input.release(key_code);
            input.clear();
        };
        app.update();
        press(&mut app, KeyCode::Enter, None);
        press(&mut app, KeyCode::KeyC, Some("c"));
        press(&mut app, KeyCode::KeyM, Some("m"));
        app.world_mut().resource_mut::<crate::systems::building::BuildPanel>().open = true;
        press(&mut app, KeyCode::Numpad1, Some("1"));
        press(&mut app, KeyCode::Enter, None);
        let said: Vec<_> = app.world_mut().resource_mut::<Messages<Try>>().drain().map(|asked| asked.event).collect();
        assert!(matches!(&said[..], [Event::Say { ent, line }] if *ent == player && line.as_str() == "cm1"), "{said:?}");
        press(&mut app, KeyCode::Enter, None);
        assert!(app.world().resource::<TextBox>().is_typing());
        press(&mut app, KeyCode::Escape, None);
        assert!(!app.world().resource::<TextBox>().is_typing() && !app.world().resource::<GameMenu>().open);
    }
}
