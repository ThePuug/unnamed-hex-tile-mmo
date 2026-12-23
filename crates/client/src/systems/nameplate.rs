//! The name over each character the player sees, but for its own.

use std::collections::HashSet;

use bevy::prelude::*;
use common_bevy::components::{entity_type::EntityType, name::CharacterName, status::Status};

use crate::{
    components::Viewed,
    systems::{closeup::{CloseupCamera, Figure}, combat_ui::{node_at, over, OFF_SCREEN}, status_marks::CHIP_PX, target_frame::NAME_FONT},
};

/// The room a name has, centred over its character, and its letters' size.
const WIDTH: f32 = 200.0;
const SIZE: f32 = 13.0;
/// How far over the bars a name stands: clear of the marks on them.
const LIFT: f32 = CHIP_PX + SIZE + 12.0;
/// How far off a name is read, and from where it fades, in world units.
const SEEN: f32 = 90.0;
const FADES: f32 = 60.0;

/// The name over a character.
#[derive(Component)]
pub struct Nameplate(Entity);

/// Keeps a name over each character that has one, faded with its distance
/// and gone past `SEEN`.
pub fn update(
    mut commands: Commands,
    characters: Query<(Entity, &CharacterName, &Transform, Option<&EntityType>, Option<&Status>), (Without<Viewed>, Without<Figure>)>,
    mut plates: Query<(Entity, &Nameplate, &mut Node, &mut TextColor)>,
    camera: Query<(&Camera, &Transform), (With<Camera3d>, Without<CloseupCamera>)>,
    scale: Res<UiScale>,
    assets: Res<AssetServer>,
) {
    let Ok((camera, eye)) = camera.single() else { return };
    let mut plated = HashSet::new();
    for (plate, &Nameplate(of), mut node, mut colour) in &mut plates {
        let Ok((_, _, stands, typ, status)) = characters.get(of) else {
            commands.entity(plate).despawn();
            continue;
        };
        plated.insert(of);
        let shown = ((SEEN - eye.translation.distance(stands.translation)) / (SEEN - FADES)).clamp(0.0, 1.0);
        let at = node_at(camera, eye, &scale, over(stands, typ, status)).filter(|_| shown > 0.0);
        node.left = Val::Px(at.map_or(OFF_SCREEN, |at| at.x - WIDTH / 2.0));
        node.top = Val::Px(at.map_or(0.0, |at| at.y - LIFT));
        colour.set_if_neq(TextColor(Color::WHITE.with_alpha(shown)));
    }
    for (character, name, ..) in characters.iter().filter(|(character, ..)| !plated.contains(character)) {
        commands.spawn((
            Nameplate(character),
            Node { position_type: PositionType::Absolute, width: Val::Px(WIDTH), left: Val::Px(OFF_SCREEN), ..default() },
            Text::new(name.as_str()),
            TextFont { font: assets.load(NAME_FONT).into(), font_size: FontSize::Px(SIZE), ..default() },
            TextLayout::justify(Justify::Center),
            TextShadow { offset: Vec2::splat(1.0), color: Color::BLACK.with_alpha(0.8) },
            TextColor(Color::WHITE),
        ));
    }
}
