//! What is typed where text is asked for: letters as the keyboard's layout
//! makes them, where every other read of a key asks which key it is
//! (`help::Keys`). While text is being typed the keys that make it do
//! nothing else ([`crate::systems::help::Help`]).

use bevy::{
    ecs::system::SystemParam,
    input::{keyboard::{Key, KeyboardInput}, ButtonState},
    prelude::*,
};

use crate::systems::help::Keys;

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
    /// What was typed since the last call, nothing while `keys` are only
    /// asked about. Called every frame, whether or not text is asked for,
    /// or what was typed before it was comes with it.
    pub fn strokes(&mut self, keys: &Keys) -> Vec<Stroke> {
        let asking = keys.are_asked_about();
        self.0.read().filter(|stroke| stroke.state == ButtonState::Pressed && makes_text(stroke.key_code) && !asking).flat_map(strokes).collect()
    }
}

fn strokes(stroke: &KeyboardInput) -> Vec<Stroke> {
    match (&stroke.logical_key, &stroke.text) {
        (Key::Backspace, _) => vec![Stroke::Erase],
        (_, Some(text)) => text.chars().filter(|letter| !letter.is_control()).map(Stroke::Letter).collect(),
        _ => Vec::new(),
    }
}

/// Whether `key` makes text, in one layout or another: all of the
/// keyboard's middle, and not the numpad, which panels are worked by. A
/// key does the one or the other, never both.
pub fn makes_text(key: KeyCode) -> bool {
    use KeyCode::*;
    matches!(
        key,
        KeyA | KeyB | KeyC | KeyD | KeyE | KeyF | KeyG | KeyH | KeyI | KeyJ | KeyK | KeyL | KeyM
            | KeyN | KeyO | KeyP | KeyQ | KeyR | KeyS | KeyT | KeyU | KeyV | KeyW | KeyX | KeyY | KeyZ
            | Digit0 | Digit1 | Digit2 | Digit3 | Digit4 | Digit5 | Digit6 | Digit7 | Digit8 | Digit9
            | Backquote | Minus | Equal | BracketLeft | BracketRight | Backslash | IntlBackslash
            | Semicolon | Quote | Comma | Period | Slash | Space | Backspace
    )
}
