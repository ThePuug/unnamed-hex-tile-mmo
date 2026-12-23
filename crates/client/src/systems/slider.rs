//! A slider as every panel draws one: a mark to each stop it has, the one
//! it stands at lit.

use bevy::prelude::*;

use super::equipment_panel::UNWORN;

/// How wide the mark a slider stands at is, and the place each has.
const LIT: f32 = 8.0;
const AT: Color = Color::srgb(0.85, 0.65, 0.13);

/// The marks of a slider of `stops`, standing at `at`, along `parent`, a
/// row that spaces them: the stop at `middle` stands taller, for a slider
/// that goes either way from it.
pub fn marks(parent: &mut ChildSpawnerCommands, stops: usize, at: usize, middle: Option<usize>) {
    for stop in 0..stops {
        let lit = stop == at;
        let (wide, tall) = match lit {
            true => (LIT, 24.0),
            false if middle == Some(stop) => (4.0, 14.0),
            false => (4.0, 8.0),
        };
        // Every mark in as wide a place, so none moves as another is lit
        parent.spawn(Node { width: Val::Px(LIT), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() }).with_children(|place| {
            place.spawn((
                Node { width: Val::Px(wide), height: Val::Px(tall), border_radius: BorderRadius::all(Val::Px(2.0)), ..default() },
                BackgroundColor(if lit { AT } else { UNWORN }),
            ));
        });
    }
}
