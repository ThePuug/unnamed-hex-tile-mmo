use bevy::prelude::*;
use crate::{
    components::*,
    plugins::lettering::{heading, number, Inked, CREAM},
    resources::Server,
};
use common_bevy::{
    systems::*,
};

pub fn setup(
    mut commands: Commands,
    query: Query<Entity, With<IsDefaultUiCamera>>,
) {
    let camera = query.single().expect("query did not return exactly one result");
    commands.spawn((
        UiTargetCamera(camera),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(14.),
            left: Val::Px(MARGIN),
            align_items: AlignItems::Baseline,
            column_gap: Val::Px(12.),
            ..default()
        },
        Pickable::IGNORE,
    ))
    .with_children(|parent| {
        for (info, font) in [(Info::Time, number(26.)), (Info::Date, heading(22.))] {
            parent.spawn((info, Text::default(), font, TextColor(CREAM), Inked));
        }
    });
}

pub fn update(
    mut query: Query<(&mut Text, &Info)>,
    server: Res<Server>,
    time: Res<Time>,
    mut shown: Local<Option<u128>>,
) {
    let wall = server.wall(server.now(time.elapsed().as_millis()));
    if *shown == Some(wall / MINUTE_MS) {
        return;
    }
    *shown = Some(wall / MINUTE_MS);
    for (mut text, info) in &mut query {
        text.set_if_neq(Text(match info {
            Info::Time => format!("{:02}:{:02}", wall % DAY_MS / HOUR_MS, wall % HOUR_MS / MINUTE_MS),
            Info::Date => Date::of(wall).to_string(),
        }));
    }
}

/// How far what is always on screen stands from the window's sides, in px.
pub const MARGIN: f32 = 22.0;

/// What the interface is laid out on, in its own pixels: a window is as tall as
/// `TALL` of them, and one too narrow for its height at least `WIDE` across, or
/// what stands by the bar would meet what stands at the window's sides.
const TALL: f32 = 1080.0;
const WIDE: f32 = 1600.0;

/// Scales the UI with the window, so that it covers the same share of any. Bevy
/// multiplies it by the window's scale factor, which is the desktop's and says
/// nothing of how much of the screen a thing takes.
pub fn scale_to_window(window: Single<&Window, With<bevy::window::PrimaryWindow>>, mut scale: ResMut<UiScale>) {
    let window = window.resolution.physical_size().as_vec2() / window.resolution.scale_factor();
    // Minimised, a window is zero tall; its HUD keeps the scale it had.
    if window.min_element() > 0.0 {
        let share = (window.y / TALL).min(window.x / WIDE);
        if scale.0 != share {
            scale.0 = share;
        }
    }
}
