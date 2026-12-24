//! What is typed where text is asked for: letters as the keyboard's layout
//! makes them, where every other read of a key asks which key it is
//! (`help::Keys`). While a line is typed every key is its (`focus`).

use bevy::{
    ecs::system::SystemParam,
    input::{keyboard::{Key, KeyboardInput}, ButtonState},
    prelude::*,
};

use crate::systems::help::Reader;

/// One stroke of what is typed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stroke {
    Letter(char),
    /// The last letter goes.
    Erase,
}

/// The strokes typed, in order. A key held repeats.
#[derive(SystemParam)]
pub struct Typed<'w, 's>(MessageReader<'w, 's, KeyboardInput>);

impl Typed<'_, '_> {
    /// What was typed since the last call with the keys the reader of `keys`
    /// has, nothing while they are only asked about. Called every frame,
    /// whether or not text is asked for, or what was typed before it was
    /// comes with it.
    pub fn strokes(&mut self, keys: &Reader) -> Vec<Stroke> {
        let asking = keys.are_asked_about();
        self.0.read().filter(|stroke| stroke.state == ButtonState::Pressed && keys.has(stroke.key_code) && !asking).flat_map(strokes).collect()
    }
}

fn strokes(stroke: &KeyboardInput) -> Vec<Stroke> {
    match (&stroke.logical_key, &stroke.text) {
        (Key::Backspace, _) => vec![Stroke::Erase],
        (_, Some(text)) => text.chars().filter(|letter| !letter.is_control()).map(Stroke::Letter).collect(),
        _ => Vec::new(),
    }
}
