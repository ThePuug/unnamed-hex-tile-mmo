//! The signs in the bottom right corner: the keys that fight, and those that
//! open a panel or do a thing nothing else on screen names, a sign over the cap of each,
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
    plugins::shell::{menu::GameMenu, Stage},
    systems::{
        building::{BuildPanel, Sheltered, KEYCODE_BUILD},
        character_panel::{CharacterPanelState, KEYCODE_CHARACTER_PANEL},
        chart::{in_hand, Reading, KEYCODE_MAP},
        help::{Keys, KEYCODE_HELP},
        input::{KEYCODE_DASH, KEYCODE_PARRY, KEYCODE_SWING},
        lock::{Lock, KEYCODE_LOCK},
        keycap::{keycap, Cap},
        levels,
        planning::{Planning, KEYCODE_PLAN},
        text_box::{FILL, MARGIN, PADDING},
    },
};

/// What a key of the row opens or does.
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

/// How many of the row's first are the keys that fight: a group of their
/// own, which stands over the rest on a screen too narrow for one row
const FIGHT: usize = 4;
/// The most the row may take, in hundredths of the window's width: what the
/// action bar leaves beside it
const ROW_VW: f32 = 30.0;

/// The row, left to right: each with the cap of its key and its sign in
/// the glyph font.
const ROW: [(Shortcut, Cap, &str); 10] = [
    (Shortcut::Swing, Cap::of(KEYCODE_SWING), "\u{f04e5}"),
    (Shortcut::Parry, Cap::of(KEYCODE_PARRY), "\u{f132}"),
    (Shortcut::Dash, Cap::of(KEYCODE_DASH), "\u{f046e}"),
    (Shortcut::Lock, Cap::of(KEYCODE_LOCK), "\u{f05b}"),
    (Shortcut::Character, Cap::of(KEYCODE_CHARACTER_PANEL), "\u{f007}"),
    (Shortcut::Build, Cap::of(KEYCODE_BUILD), "\u{f08ea}"),
    (Shortcut::Map, Cap::of(KEYCODE_MAP), "\u{f279}"),
    (Shortcut::Plan, Cap::of(KEYCODE_PLAN), "\u{f0821}"),
    (Shortcut::Help, Cap::of(KEYCODE_HELP), "\u{f128}"),
    (Shortcut::Menu, Cap::of(KeyCode::Escape), "\u{f0c9}"),
];

const SIGN_PX: f32 = 22.0;
const LIT: Color = Color::srgb(1.0, 0.9, 0.6);
const PLAIN: Color = Color::srgb(0.85, 0.85, 0.85);
const DIM: Color = Color::srgb(0.38, 0.38, 0.38);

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
            Shade::Plain => PLAIN,
            Shade::Lit => LIT,
        }
    }
}

/// The row's root.
#[derive(Component)]
pub struct Row;

/// How many steps of its build the character holds and has yet to place, on the
/// sign of the panel that places them; nothing where there is none.
#[derive(Component)]
pub struct Unplaced;

pub fn setup(mut commands: Commands, camera: Single<Entity, With<IsDefaultUiCamera>>, assets: Res<AssetServer>) {
    let font: Handle<Font> = assets.load("fonts/IosevkaNerdFont-Regular.ttf");
    commands
        .spawn((
            UiTargetCamera(*camera),
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(MARGIN),
                bottom: Val::Px(MARGIN),
                max_width: Val::Vw(ROW_VW),
                flex_wrap: FlexWrap::Wrap,
                justify_content: JustifyContent::FlexEnd,
                ..default()
            },
            Visibility::Hidden,
            Pickable::IGNORE,
            Row,
        ))
        .with_children(|row| {
            let (fight, rest) = ROW.split_at(FIGHT);
            for group in [fight, rest] {
                row.spawn((Node { padding: UiRect::all(Val::Px(PADDING)), column_gap: Val::Px(10.0), ..default() }, BackgroundColor(FILL))).with_children(|row| {
                    for &(shortcut, cap, sign) in group {
                        row.spawn(Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: Val::Px(4.0), ..default() }).with_children(|entry| {
                            entry.spawn((shortcut, Text::new(sign), TextFont { font: font.clone().into(), font_size: FontSize::Px(SIGN_PX), ..default() }, TextColor(PLAIN)));
                            keycap(entry, cap);
                            if shortcut == Shortcut::Character {
                                entry.spawn((
                                    Unplaced,
                                    Text::default(),
                                    TextFont { font_size: FontSize::Px(13.0), ..default() },
                                    TextColor(levels::GOLD),
                                    TextShadow { offset: Vec2::splat(1.0), color: Color::BLACK },
                                    Node { position_type: PositionType::Absolute, top: Val::Px(-6.0), right: Val::Px(-6.0), ..default() },
                                ));
                            }
                        });
                    }
                });
            }
        });
}

/// Shows the row while a player has its character in the world and no menu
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
    mut row: Single<&mut Visibility, With<Row>>,
    mut count: Single<&mut Text, With<Unplaced>>,
    mut signs: Query<(&Shortcut, &mut TextColor)>,
) {
    // A view has no character, and its keys act on nothing
    let player = player.single().ok().filter(|_| *stage.get() == Stage::Playing && !menu.open);
    row.set_if_neq(if player.is_some() { Visibility::Visible } else { Visibility::Hidden });
    let Some((ent, worn, endurance, target, attrs)) = player else { return };
    let unplaced = attrs.map_or(0, |attrs| ActorAttributes::unplaced(&attrs.pairs(), attrs.total_level()));
    let said = if unplaced > 0 { unplaced.to_string() } else { String::new() };
    if count.0 != said {
        count.0 = said;
    }
    let sprints = buffers.get(&ent).is_some_and(|buffer| buffer.sprints);
    let pays = |cost: f32| endurance.is_some_and(|endurance| endurance.state >= cost);
    for (shortcut, mut colour) in &mut signs {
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
        colour.set_if_neq(TextColor(shade.colour()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What it takes, it may take together: two claims on one resource stop
    /// the client on its first frame.
    #[test]
    fn the_row_can_be_shaded() {
        IntoSystem::into_system(update).initialize(&mut World::new());
    }

    /// Each entry is its own, under a key and a sign of its own.
    #[test]
    fn no_two_entries_share_a_key_or_a_sign() {
        for (at, (shortcut, cap, sign)) in ROW.into_iter().enumerate() {
            for (other, other_cap, other_sign) in &ROW[at + 1..] {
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
