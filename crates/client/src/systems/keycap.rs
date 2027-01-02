//! How the UI names a key wherever it names one: a small cut stone with one
//! key on it, the same in every panel, hint and slot, carrying the keys it
//! stands for ([`Names`]), so help can show what a key does beside it.

use bevy::prelude::*;

use crate::plugins::{lettering::{number, INK}, stone::Stone};

/// A cap's size: as wide as it is tall, and wider where its key's name is,
/// which is at most [`KEY_CHARS`] characters.
const CAP_PX: f32 = 25.0;
pub const KEY_CHARS: usize = 4;
/// Room for the widest cap, where caps stand in a column of their own
pub const KEY_WIDTH: f32 = 46.0;
const KEY_FONT: f32 = 14.0;
/// What a hint writes between caps and after them, on stone.
const HINT_FONT: f32 = 17.0;

/// The keys a cap stands for: its own, or every key of the run it ends.
#[derive(Component)]
pub struct Names(pub Vec<KeyCode>);

/// A key and the name a cap shows for it. One is made only where the
/// compiler evaluates it ([`cap!`](crate::cap), [`caps!`](crate::caps)),
/// so a key with no name, or a name too long for a cap, does not build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cap {
    key: KeyCode,
    name: &'static str,
}

impl Cap {
    /// The cap for `key`. Panics where the key has no name here, or its
    /// name is longer than [`KEY_CHARS`]: call it through `cap!`, which
    /// makes that a build error.
    pub const fn of(key: KeyCode) -> Cap {
        let name = match key {
            KeyCode::Numpad0 | KeyCode::Digit0 => "0",
            KeyCode::Numpad1 | KeyCode::Digit1 => "1",
            KeyCode::Numpad2 | KeyCode::Digit2 => "2",
            KeyCode::Numpad3 | KeyCode::Digit3 => "3",
            KeyCode::Numpad4 | KeyCode::Digit4 => "4",
            KeyCode::Numpad5 | KeyCode::Digit5 => "5",
            KeyCode::Numpad6 | KeyCode::Digit6 => "6",
            KeyCode::Numpad7 | KeyCode::Digit7 => "7",
            KeyCode::Numpad8 | KeyCode::Digit8 => "8",
            KeyCode::Numpad9 | KeyCode::Digit9 => "9",
            KeyCode::NumpadEnter | KeyCode::Enter => "Ent",
            KeyCode::NumpadDecimal | KeyCode::Period => ".",
            KeyCode::NumpadSubtract | KeyCode::Minus => "-",
            KeyCode::NumpadAdd => "+",
            KeyCode::NumpadMultiply => "*",
            KeyCode::NumpadDivide | KeyCode::Slash => "/",
            KeyCode::Equal => "=",
            KeyCode::Comma => ",",
            KeyCode::ArrowUp => "Up",
            KeyCode::ArrowDown => "Dn",
            KeyCode::ArrowLeft => "Lt",
            KeyCode::ArrowRight => "Rt",
            KeyCode::Escape => "Esc",
            KeyCode::Backspace => "Bksp",
            KeyCode::Tab => "Tab",
            KeyCode::Space => "Spc",
            KeyCode::Backquote => "`",
            KeyCode::AltLeft => "Alt",
            KeyCode::AltRight => "RAlt",
            KeyCode::ControlLeft | KeyCode::ControlRight => "Ctrl",
            KeyCode::ShiftLeft => "Shft",
            KeyCode::ShiftRight => "RShf",
            KeyCode::KeyA => "A",
            KeyCode::KeyB => "B",
            KeyCode::KeyC => "C",
            KeyCode::KeyD => "D",
            KeyCode::KeyE => "E",
            KeyCode::KeyF => "F",
            KeyCode::KeyG => "G",
            KeyCode::KeyH => "H",
            KeyCode::KeyI => "I",
            KeyCode::KeyJ => "J",
            KeyCode::KeyK => "K",
            KeyCode::KeyL => "L",
            KeyCode::KeyM => "M",
            KeyCode::KeyN => "N",
            KeyCode::KeyO => "O",
            KeyCode::KeyP => "P",
            KeyCode::KeyQ => "Q",
            KeyCode::KeyR => "R",
            KeyCode::KeyS => "S",
            KeyCode::KeyT => "T",
            KeyCode::KeyU => "U",
            KeyCode::KeyV => "V",
            KeyCode::KeyW => "W",
            KeyCode::KeyX => "X",
            KeyCode::KeyY => "Y",
            KeyCode::KeyZ => "Z",
            KeyCode::F1 => "F1",
            KeyCode::F2 => "F2",
            KeyCode::F3 => "F3",
            KeyCode::F4 => "F4",
            KeyCode::F5 => "F5",
            KeyCode::F6 => "F6",
            KeyCode::F7 => "F7",
            KeyCode::F8 => "F8",
            KeyCode::F9 => "F9",
            KeyCode::F10 => "F10",
            KeyCode::F11 => "F11",
            KeyCode::F12 => "F12",
            _ => panic!("this key has no name for a cap: give it one in `Cap::of`"),
        };
        assert!(name.len() <= KEY_CHARS, "a key's name is at most `KEY_CHARS` characters");
        Cap { key, name }
    }

    /// The caps for `keys`, in their order.
    pub const fn each<const N: usize>(keys: [KeyCode; N]) -> [Cap; N] {
        let mut caps = [Cap::of(KeyCode::Numpad0); N];
        let mut at = 0;
        while at < N {
            caps[at] = Cap::of(keys[at]);
            at += 1;
        }
        caps
    }

    pub fn key(self) -> KeyCode {
        self.key
    }
}

/// The [`Cap`] for a key, made as the program is built.
#[macro_export]
macro_rules! cap {
    ($key:expr) => {
{
            const CAP: $crate::systems::keycap::Cap = $crate::systems::keycap::Cap::of($key);
            CAP
        }
    };
}

/// The [`Cap`]s for an array of keys, made as the program is built.
#[macro_export]
macro_rules! caps {
    ($keys:expr) => {
{
            const CAPS: [$crate::systems::keycap::Cap; $keys.len()] = $crate::systems::keycap::Cap::each($keys);
            CAPS
        }
    };
}

/// Spawns a cap standing for `names`, labelled `key`, under `parent`,
/// placed by `place`: its position and offsets are kept, the cap's size set.
fn cap_at<'a>(parent: &'a mut ChildSpawnerCommands, cap: Cap, names: Vec<KeyCode>, place: Node) -> EntityCommands<'a> {
    let name = cap.name;
    let mut cap = parent.spawn((
        Node {
            min_width: Val::Px(CAP_PX),
            height: Val::Px(CAP_PX),
            flex_shrink: 0.0,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            // Its letter stands on its face, over the dark of its foot
            padding: UiRect { left: Val::Px(7.), right: Val::Px(7.), top: Val::Px(0.), bottom: Val::Px(2.) },
            ..place
        },
        Stone::Cap,
        Names(names),
    ));
    cap.with_children(|c| {
        c.spawn((Text::new(name), number(KEY_FONT), TextColor(INK)));
    });
    cap
}

/// Spawns a cap for `key` under `parent`, placed by `place`. Returns the
/// cap, for a marker or a visibility.
pub fn keycap_at<'a>(parent: &'a mut ChildSpawnerCommands, key: Cap, place: Node) -> EntityCommands<'a> {
    cap_at(parent, key, vec![key.key], place)
}

/// A cap for `key` in its parent's flow.
pub fn keycap<'a>(parent: &'a mut ChildSpawnerCommands, key: Cap) -> EntityCommands<'a> {
    keycap_at(parent, key, Node::default())
}

/// A cap for `key` half off a slot's top-left corner, as every slot names
/// the key that works it.
pub fn corner_keycap<'a>(parent: &'a mut ChildSpawnerCommands, key: Cap) -> EntityCommands<'a> {
    keycap_at(parent, key, Node { position_type: PositionType::Absolute, top: Val::Px(-8.), left: Val::Px(-6.), ..default() })
}

/// What a hint says: its keys, with what stands between their caps — a
/// dash for a run of keys, capped at its ends, a slash for either — and
/// what they do.
pub struct Hint<'a> {
    keys: Vec<Cap>,
    run: bool,
    does: &'a str,
}

impl<'a> Hint<'a> {
    pub fn key(key: Cap, does: &'a str) -> Self {
        Hint { keys: vec![key], run: false, does }
    }

    /// The keys of `run`, in order.
    pub fn range(run: &[Cap], does: &'a str) -> Self {
        Hint { keys: run.to_vec(), run: true, does }
    }

    /// Any one of `keys`.
    pub fn either(keys: &[Cap], does: &'a str) -> Self {
        Hint { keys: keys.to_vec(), run: false, does }
    }
}

fn hint_text(parent: &mut ChildSpawnerCommands, text: &str, margin: UiRect, colour: Color) {
    parent.spawn((
        Text::new(text),
        TextFont { font_size: FontSize::Px(HINT_FONT), ..default() },
        TextColor(colour),
        Node { margin, ..default() },
    ));
}

/// A hint's caps along `row`, and what joins them.
fn caps_of(row: &mut ChildSpawnerCommands, hint: &Hint, colour: Color) {
    if hint.run {
        let (Some(&first), Some(&last)) = (hint.keys.first(), hint.keys.last()) else { return };
        let names: Vec<KeyCode> = hint.keys.iter().map(|cap| cap.key).collect();
        cap_at(row, first, names.clone(), Node::default());
        hint_text(row, "\u{2013}", UiRect::default(), colour);
        cap_at(row, last, names, Node::default());
    } else {
        for (i, &key) in hint.keys.iter().enumerate() {
            if i > 0 {
                hint_text(row, "/", UiRect::default(), colour);
            }
            keycap(row, key);
        }
    }
}

/// A line of hints on stone under `parent`, after `title` where there is one.
pub fn hint_row(parent: &mut ChildSpawnerCommands, title: Option<&str>, hints: &[Hint]) {
    hint_row_in(parent, title, hints, INK);
}

/// The same, written in `colour`, on what is not stone.
pub fn hint_row_in(parent: &mut ChildSpawnerCommands, title: Option<&str>, hints: &[Hint], colour: Color) {
    parent
        .spawn(Node { flex_direction: FlexDirection::Row, align_items: AlignItems::Center, column_gap: Val::Px(5.), row_gap: Val::Px(4.), flex_wrap: FlexWrap::Wrap, ..default() })
        .with_children(|row| {
            if let Some(title) = title {
                hint_text(row, title, UiRect::right(Val::Px(12.)), colour);
            }
            for h in hints {
                caps_of(row, h, colour);
                hint_text(row, h.does, UiRect::right(Val::Px(12.)), colour);
            }
        });
}

/// Hints stacked under `parent`, one to a line, their caps in a column of
/// their own.
pub fn hint_column(parent: &mut ChildSpawnerCommands, hints: &[Hint], place: Node) {
    parent
        .spawn(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(9.), ..place })
        .with_children(|column| {
            for h in hints {
                column
                    .spawn(Node { align_items: AlignItems::Center, column_gap: Val::Px(8.), ..default() })
                    .with_children(|row| {
                        row.spawn(Node { min_width: Val::Px(KEY_WIDTH), justify_content: JustifyContent::FlexEnd, align_items: AlignItems::Center, column_gap: Val::Px(5.), ..default() }).with_children(|caps| caps_of(caps, h, INK));
                        hint_text(row, h.does, UiRect::default(), INK);
                    });
            }
        });
}
