//! The signs down the right side: the keys that fight, and those that
//! open a panel or do a thing nothing else on screen names, a sign beside the cap of each,
//! so a player finds them without being told. A sign is lit while what its
//! key opens is open and dim while its key would do nothing here, never
//! gone, so what a map or a hub allows is known before there is one. The
//! character's is lit too while it holds a step of its build to place, and how
//! many stands on it. The
//! caps are where help says what each key does (`help::show`).

use bevy::prelude::*;

use common_bevy::{
    components::{behaviour::PlayerControlled, equipment::Equipment, resources::Endurance, target::Target, Actor, ActorAttributes},
    resources::InputQueues,
    settings::{Setting, Settings},
    tuning::Tuning,
};

use crate::{
    plugins::{lettering::{number, Inked, CREAM, GOLD}, shell::{menu::GameMenu, Stage}, signs::{sign, Sign}},
    systems::{
        building::{BuildPanel, Sheltered, KEYCODE_BUILD},
        character_panel::{CharacterPanelState, KEYCODE_CHARACTER_PANEL},
        chart::{in_hand, Reading, KEYCODE_MAP},
        help::{Keys, KEYCODE_HELP},
        input::{KEYCODE_DASH, KEYCODE_PARRY, KEYCODE_SWING},
        lock::{Lock, KEYCODE_LOCK},
        keycap::{keycap, Cap},
        planning::{Planning, KEYCODE_PLAN},
        ui::MARGIN,
    },
};

/// What a key of the column opens or does.
#[derive(Clone, Copy, Component, Debug, PartialEq, Eq)]
pub enum Shortcut {
    Swing,
    Parry,
    Dash,
    Lock,
    Character,
    Build,
    Map,
    Plan,
    Help,
    Menu,
}

/// The column, from its top: each with the cap of its key and its sign.
const COLUMN: [(Shortcut, Cap, Sign); 10] = [
    (Shortcut::Swing, Cap::of(KEYCODE_SWING), Sign::Swing),
    (Shortcut::Parry, Cap::of(KEYCODE_PARRY), Sign::Parry),
    (Shortcut::Dash, Cap::of(KEYCODE_DASH), Sign::Dash),
    (Shortcut::Lock, Cap::of(KEYCODE_LOCK), Sign::Lock),
    (Shortcut::Character, Cap::of(KEYCODE_CHARACTER_PANEL), Sign::Character),
    (Shortcut::Build, Cap::of(KEYCODE_BUILD), Sign::Build),
    (Shortcut::Map, Cap::of(KEYCODE_MAP), Sign::Map),
    (Shortcut::Plan, Cap::of(KEYCODE_PLAN), Sign::Plan),
    (Shortcut::Help, Cap::of(KEYCODE_HELP), Sign::Help),
    (Shortcut::Menu, Cap::of(KeyCode::Escape), Sign::Menu),
];

const SIGN_PX: f32 = 27.0;
/// From one of the column to the next, and how far its foot stands from the window's
const STEP_PX: f32 = 41.0;
const FOOT_PX: f32 = 28.0;
const DIM: Color = Color::srgb_u8(0x9a, 0x93, 0x7f);

/// How a sign is drawn: its key would do nothing here, would act, or has
/// what it opens open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shade {
    Dim,
    Plain,
    Lit,
}

impl Shade {
    /// Lit where what the key opens `is_open`, which its key then shuts
    /// wherever the player stands; else as the key `acts` or not.
    fn of(is_open: bool, acts: bool) -> Shade {
        match (is_open, acts) {
            (true, _) => Shade::Lit,
            (false, true) => Shade::Plain,
            (false, false) => Shade::Dim,
        }
    }

    fn colour(self) -> Color {
        match self {
            Shade::Dim => DIM,
            Shade::Plain => CREAM,
            Shade::Lit => GOLD,
        }
    }
}

/// The column's root.
#[derive(Component)]
pub struct Column;

/// How many steps of its build the character holds and has yet to place, on the
/// sign of the panel that places them; nothing where there is none.
#[derive(Component)]
pub struct Unplaced;

pub fn setup(mut commands: Commands, camera: Single<Entity, With<IsDefaultUiCamera>>) {
    commands
        .spawn((
            UiTargetCamera(*camera),
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(MARGIN),
                bottom: Val::Px(FOOT_PX),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::FlexEnd,
                ..default()
            },
            Visibility::Hidden,
            Pickable::IGNORE,
            Column,
        ))
        .with_children(|column| {
            for (shortcut, cap, drawn) in COLUMN {
                column.spawn(Node { height: Val::Px(STEP_PX), align_items: AlignItems::Center, column_gap: Val::Px(10.0), ..default() }).with_children(|entry| {
                    keycap(entry, cap);
                    entry.spawn((shortcut, sign(drawn, SIGN_PX, CREAM)));
                    if shortcut == Shortcut::Character {
                        entry.spawn((
                            Unplaced,
                            Text::default(),
                            number(17.0),
                            TextColor(GOLD),
                            Inked,
                            Node { position_type: PositionType::Absolute, top: Val::Px(-5.0), right: Val::Px(-8.0), ..default() },
                        ));
                    }
                });
            }
        });
}

/// Shows the column while a player has its character in the world and no menu
/// over it, and shades each sign.
#[allow(clippy::too_many_arguments)]
pub fn update(
    keys: Keys,
    stage: Res<State<Stage>>,
    menu: Res<GameMenu>,
    character: Res<CharacterPanelState>,
    build: Res<BuildPanel>,
    reading: Res<Reading>,
    planning: Res<Planning>,
    sheltered: Res<Sheltered>,
    lock: Res<Lock>,
    (tuning, settings, buffers): (Res<Tuning>, Res<Settings>, Res<InputQueues>),
    player: Query<(Entity, Option<&Equipment>, Option<&Endurance>, Option<&Target>, Option<&ActorAttributes>), (With<Actor>, With<PlayerControlled>)>,
    mut column: Single<&mut Visibility, With<Column>>,
    mut count: Single<&mut Text, With<Unplaced>>,
    mut signs: Query<(&Shortcut, &mut ImageNode)>,
) {
    // A view has no character, and its keys act on nothing
    let player = player.single().ok().filter(|_| *stage.get() == Stage::Playing && !menu.open);
    column.set_if_neq(if player.is_some() { Visibility::Visible } else { Visibility::Hidden });
    let Some((ent, worn, endurance, target, attrs)) = player else { return };
    let unplaced = attrs.map_or(0, |attrs| ActorAttributes::unplaced(&attrs.pairs(), attrs.total_level()));
    let said = if unplaced > 0 { unplaced.to_string() } else { String::new() };
    if count.0 != said {
        count.0 = said;
    }
    let sprints = buffers.get(&ent).is_some_and(|buffer| buffer.sprints);
    let pays = |cost: f32| endurance.is_some_and(|endurance| endurance.state >= cost);
    for (shortcut, mut sign) in &mut signs {
        let shade = match shortcut {
            Shortcut::Swing => Shade::Plain,
            Shortcut::Parry => Shade::of(false, pays(tuning.parry_cost)),
            Shortcut::Dash => Shade::of(sprints, pays(settings.get(Setting::DashCost) as f32)),
            Shortcut::Lock => Shade::of(lock.foe.is_some(), target.is_some_and(|target| target.entity.is_some())),
            Shortcut::Character => Shade::of(character.visible || unplaced > 0, true),
            Shortcut::Build => Shade::of(build.open, true),
            Shortcut::Map => Shade::of(reading.open(), worn.and_then(in_hand).is_some()),
            Shortcut::Plan => Shade::of(planning.open(), sheltered.0),
            Shortcut::Help => Shade::of(keys.are_asked_about(), true),
            Shortcut::Menu => Shade::Plain,
        };
        if sign.color != shade.colour() {
            sign.color = shade.colour();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What it takes, it may take together: two claims on one resource stop
    /// the client on its first frame.
    #[test]
    fn the_column_can_be_shaded() {
        IntoSystem::into_system(update).initialize(&mut World::new());
    }

    /// Each entry is its own, under a key and a sign of its own.
    #[test]
    fn no_two_entries_share_a_key_or_a_sign() {
        for (at, (shortcut, cap, sign)) in COLUMN.into_iter().enumerate() {
            for (other, other_cap, other_sign) in &COLUMN[at + 1..] {
                assert!(shortcut != *other && cap.key() != other_cap.key() && sign != *other_sign, "{shortcut:?} and {other:?}");
            }
        }
    }

    /// What is open is lit wherever the player has gone since, as its key
    /// still shuts it.
    #[test]
    fn a_sign_is_lit_while_open_and_dim_where_its_key_does_nothing() {
        assert_eq!([Shade::of(true, false), Shade::of(true, true), Shade::of(false, true), Shade::of(false, false)], [Shade::Lit, Shade::Lit, Shade::Plain, Shade::Dim]);
    }
}
