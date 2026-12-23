//! How the client reads a key: every press a player makes is read through
//! [`Keys`], with what it does. While [`KEYCODE_HELP`] is held a press acts
//! on nothing; what each reader would have done with it shows beside the
//! cap that names the key, or at one shared spot where none does. The
//! dev console reads raw `ButtonInput`, and has no help. The
//! same tooltip shows what a [`Describes`] node says while the pointer
//! rests on it and no key is asked about.

use std::{borrow::Cow, collections::HashSet};

use bevy::{diagnostic::FrameCount, ecs::system::SystemParam, picking::{hover::HoverMap, pointer::PointerId}, prelude::*, window::PrimaryWindow};

use crate::systems::{gathering::KEYCODE_CLOSE, keycap::Names};

/// The key held to ask what the others do.
pub const KEYCODE_HELP: KeyCode = KeyCode::AltRight;

/// What help says of itself, until a key is asked about.
const ASKING: &str = "Press a key to see what it does";

/// Room between a tooltip and the cap it stands over, and the screen's edge.
const GAP_PX: f32 = 6.0;
/// The shared spot's height over the screen's bottom, for keys no cap names:
/// over the resource bars' line and the action bar's.
const SHARED_VW: f32 = 2.0 * crate::systems::resource_bars::LINE_VW + 2.0;
const TIP_WIDTH_PX: f32 = 320.0;
const TIP_FONT: f32 = 14.0;
const TIP_TEXT: Color = Color::srgb(0.95, 0.95, 0.95);
const TIP_FILL: Color = Color::srgba(0.06, 0.06, 0.06, 0.95);
const TIP_EDGE: Color = Color::srgb(0.5, 0.5, 0.5);

/// What was asked of the keys while help is held.
#[derive(Resource, Default)]
pub struct Help {
    /// The key last asked about, the frame it was, and what each reader
    /// would have done with it there
    asked: Option<(KeyCode, u32, Vec<Cow<'static, str>>)>,
    /// Keys pressed while asking: they act on nothing until released
    spent: HashSet<KeyCode>,
    /// Whether text is being typed: the keys that make it act on nothing
    typing: bool,
}

/// The keyboard as a player works it. Each read names what the key does:
/// while help is held, a press made then does nothing and says so instead.
#[derive(SystemParam)]
pub struct Keys<'w> {
    input: ResMut<'w, ButtonInput<KeyCode>>,
    help: ResMut<'w, Help>,
    frame: Res<'w, FrameCount>,
}

impl Keys<'_> {
    /// Says whether text is being typed from here on (`typing::Typed`),
    /// when the keys that make it do nothing else.
    pub fn set_typing(&mut self, typing: bool) {
        if self.help.typing != typing {
            self.help.typing = typing;
        }
    }

    /// Whether `key` is taken up by text being typed.
    fn types(&self, key: KeyCode) -> bool {
        self.help.typing && crate::systems::typing::makes_text(key)
    }

    /// Whether `key` went down this frame, to do what `does` says.
    pub fn pressed(&mut self, key: KeyCode, does: impl Into<Cow<'static, str>>) -> bool {
        self.read(key, does.into(), false)
    }

    /// [`Self::pressed`], and the press is taken: no reader after this one
    /// sees it.
    pub fn take(&mut self, key: KeyCode, does: impl Into<Cow<'static, str>>) -> bool {
        self.read(key, does.into(), true)
    }

    /// Whether a panel is left by a step, doing what `does` says: by
    /// [`KEYCODE_CLOSE`] or by Escape, whichever went down, and taken. The
    /// panel that has the numpad reads it, once a frame, for whatever of its own is
    /// innermost: a choice let go, then the panel shut.
    pub fn back(&mut self, does: &'static str) -> bool {
        self.take(KEYCODE_CLOSE, does) | self.escaped(does)
    }

    /// Whether Escape went down to do what `does` says, and is taken: for
    /// a panel's box whose digits are typed, which [`Self::back`]'s 0 is one
    /// of. Never while a line is typed, which Escape leaves first.
    pub fn escaped(&mut self, does: &'static str) -> bool {
        !self.help.typing && self.take(KeyCode::Escape, does)
    }

    /// Whether `key` is held, doing what `does` says while it is. A key
    /// held since before help was asked keeps acting; one pressed while it
    /// was does nothing until it is pressed again.
    pub fn held(&mut self, key: KeyCode, does: impl Into<Cow<'static, str>>) -> bool {
        if self.types(key) {
            return false;
        }
        if self.input.just_pressed(key) && self.are_asked_about() {
            self.ask(key, does.into());
        }
        !self.help.spent.contains(&key) && self.input.pressed(key)
    }

    /// Whether `key` was let go this frame. Letting go says nothing of its
    /// own: it ends what the key's press or hold said it does, and a key
    /// pressed while help was asked began nothing to end.
    pub fn released(&self, key: KeyCode) -> bool {
        !self.types(key) && self.input.just_released(key) && !self.help.spent.contains(&key)
    }

    fn read(&mut self, key: KeyCode, does: Cow<'static, str>, take: bool) -> bool {
        if !self.input.just_pressed(key) || self.types(key) {
            return false;
        }
        if take {
            self.input.clear_just_pressed(key);
        }
        if self.are_asked_about() {
            self.ask(key, does);
            return false;
        }
        true
    }

    /// Whether help is held, and keys pressed say what they do.
    pub fn are_asked_about(&self) -> bool {
        self.input.pressed(KEYCODE_HELP)
    }

    /// Notes what `key` does, beside what other readers said of it this
    /// frame.
    fn ask(&mut self, key: KeyCode, does: Cow<'static, str>) {
        let frame = self.frame.0;
        self.help.spent.insert(key);
        match &mut self.help.asked {
            Some((asked, at, said)) if *asked == key && *at == frame => {
                if !said.contains(&does) {
                    said.push(does);
                }
            }
            asked => *asked = Some((key, frame, vec![does])),
        }
    }
}

/// What a node is, shown over it while the pointer rests on it: its owner
/// keeps it current
#[derive(Component, Default)]
pub struct Describes(pub String);

/// The tooltip help shows.
#[derive(Component)]
pub struct Tooltip;

#[derive(Component)]
pub struct TooltipText;

pub fn setup(mut commands: Commands) {
    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                max_width: Val::Px(TIP_WIDTH_PX),
                padding: UiRect::axes(Val::Px(8.), Val::Px(5.)),
                border: UiRect::all(Val::Px(1.)),
                border_radius: BorderRadius::all(Val::Px(3.)),
                ..default()
            },
            BackgroundColor(TIP_FILL),
            BorderColor::all(TIP_EDGE),
            GlobalZIndex(i32::MAX),
            Visibility::Hidden,
            Pickable::IGNORE,
            Tooltip,
        ))
        .with_children(|tip| {
            tip.spawn((Text::new(""), TextFont { font_size: FontSize::Px(TIP_FONT), ..default() }, TextColor(TIP_TEXT), TooltipText));
        });
}

/// Shows what the key last asked about does while help is held, over the
/// first cap on screen that names it, else at the shared spot; with none
/// asked yet, what help itself is for, over its own; with help let go, what
/// the node the pointer rests on describes, over it. Frees a spent key once
/// it is let go.
pub fn show(
    mut help: ResMut<Help>,
    input: Res<ButtonInput<KeyCode>>,
    caps: Query<(&Names, &ComputedNode, &UiGlobalTransform, &InheritedVisibility)>,
    described: Query<(&Describes, &ComputedNode, &UiGlobalTransform, &InheritedVisibility)>,
    hover: Res<HoverMap>,
    mut tip: Query<(&mut Node, &mut Visibility, &ComputedNode), With<Tooltip>>,
    mut text: Query<&mut Text, With<TooltipText>>,
    window: Query<&Window, With<PrimaryWindow>>,
) {
    help.spent.retain(|key| input.pressed(*key));
    if !input.pressed(KEYCODE_HELP) {
        help.asked = None;
    }
    let (Ok((mut node, mut visibility, size)), Ok(mut text)) = (tip.single_mut(), text.single_mut()) else { return };
    let rested = || hover.get(&PointerId::Mouse).and_then(|hits| hits.keys().find_map(|&hit| {
        described.get(hit).ok().filter(|(_, node, _, shown)| shown.get() && node.size().x > 0.0)
    }));
    let cap_of = |key: KeyCode| caps
        .iter()
        .find(|(names, cap, _, shown)| shown.get() && cap.size().x > 0.0 && names.0.contains(&key))
        .map(|(_, cap, transform, _)| (cap, transform));
    let (now, over) = match &help.asked {
        Some((key, _, said)) => (said.join("\n"), cap_of(*key)),
        // Where text is typed the key may be half of a letter
        None if input.pressed(KEYCODE_HELP) && !help.typing => (ASKING.to_owned(), cap_of(KEYCODE_HELP)),
        None => match rested() {
            Some((describes, node, transform, _)) => (describes.0.clone(), Some((node, transform))),
            None => {
                visibility.set_if_neq(Visibility::Hidden);
                return;
            }
        },
    };
    let Ok(window) = window.single() else { return };
    // In the tooltip's own units, which `UiScale` and the desktop's scale
    // both shrink, as the cap's place and the tooltip's width are.
    let screen = window.physical_size().as_vec2() * size.inverse_scale_factor();
    let wide = size.size().x * size.inverse_scale_factor();
    if text.0 != now {
        text.0 = now;
    }
    let (left, bottom) = match over {
        Some((cap, transform)) => {
            let scale = cap.inverse_scale_factor();
            let centre = transform.affine().translation * scale;
            let top = centre.y - cap.size().y * scale / 2.0;
            (centre.x - wide / 2.0, screen.y - top + GAP_PX)
        }
        None => ((screen.x - wide) / 2.0, screen.x * SHARED_VW / 100.0),
    };
    node.left = Val::Px(left.clamp(GAP_PX, (screen.x - wide - GAP_PX).max(GAP_PX)));
    node.bottom = Val::Px(bottom);
    visibility.set_if_neq(Visibility::Visible);
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;

    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>().init_resource::<Help>().init_resource::<FrameCount>();
        app
    }

    /// A frame in which `keys` go down, the rest held as they were.
    fn press(app: &mut App, keys: &[KeyCode]) {
        let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        input.clear();
        for key in keys {
            input.press(*key);
        }
    }

    /// Whether G, read as a press, and A, read as a held key, act.
    fn read(app: &mut App) -> (bool, bool) {
        app.world_mut()
            .run_system_once(|mut keys: Keys| (keys.pressed(KeyCode::KeyG, "Gather"), keys.held(KeyCode::KeyA, "Move")))
            .unwrap()
    }

    #[test]
    fn a_press_while_help_is_held_does_nothing_and_says_what_it_would_do() {
        let mut app = app();
        press(&mut app, &[KEYCODE_HELP, KeyCode::KeyG]);
        assert_eq!(read(&mut app), (false, false));
        let asked = app.world().resource::<Help>().asked.clone().map(|(key, _, said)| (key, said));
        assert_eq!(asked, Some((KeyCode::KeyG, vec![Cow::from("Gather")])));
    }

    #[test]
    fn a_key_let_go_is_read_once_unless_its_press_was_only_asked_about() {
        let released = |app: &mut App| app.world_mut().run_system_once(|keys: Keys| keys.released(KeyCode::KeyA)).unwrap();
        let mut app = app();
        press(&mut app, &[KeyCode::KeyA]);
        assert!(!released(&mut app));
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().release(KeyCode::KeyA);
        assert!(released(&mut app));
        press(&mut app, &[]);
        assert!(!released(&mut app), "the frame after, it is not let go again");

        press(&mut app, &[KEYCODE_HELP, KeyCode::KeyA]);
        assert_eq!(read(&mut app), (false, false));
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().release(KeyCode::KeyA);
        assert!(!released(&mut app), "a press that only asked ends nothing");
    }

    #[test]
    fn a_key_held_from_before_keeps_acting() {
        let mut app = app();
        press(&mut app, &[KeyCode::KeyA]);
        assert_eq!(read(&mut app), (false, true));
        press(&mut app, &[KEYCODE_HELP]);
        assert_eq!(read(&mut app), (false, true), "help held after it, it still acts");
    }

    /// One press leaves one thing: 0 and Escape both leave a panel by a step
    /// and are taken, so what is under it stays, and Escape is the line's
    /// while one is typed.
    #[test]
    fn a_panel_is_left_by_one_press_which_nothing_under_it_sees() {
        let mut app = app();
        let back = |app: &mut App| app.world_mut().run_system_once(|mut keys: Keys| keys.back("Close")).unwrap();
        for key in [KEYCODE_CLOSE, KeyCode::Escape] {
            press(&mut app, &[key]);
            assert!(back(&mut app), "{key:?} leaves the panel on top");
            assert!(!back(&mut app), "and not the one under it");
            app.world_mut().resource_mut::<ButtonInput<KeyCode>>().release(key);
        }
        app.world_mut().run_system_once(|mut keys: Keys| keys.set_typing(true)).unwrap();
        press(&mut app, &[KeyCode::Escape]);
        assert!(!back(&mut app), "the line typed is over the panel");
    }

    /// While text is typed a letter is a letter, and nothing else.
    #[test]
    fn the_keys_that_make_text_do_nothing_else_while_it_is_typed() {
        let mut app = app();
        app.world_mut().run_system_once(|mut keys: Keys| keys.set_typing(true)).unwrap();
        press(&mut app, &[KeyCode::KeyG, KeyCode::KeyA, KeyCode::Numpad8]);
        assert_eq!(read(&mut app), (false, false));
        assert!(app.world_mut().run_system_once(|mut keys: Keys| keys.pressed(KeyCode::Numpad8, "Up")).unwrap(), "the numpad works on");
        app.world_mut().run_system_once(|mut keys: Keys| keys.set_typing(false)).unwrap();
        assert_eq!(read(&mut app), (true, true));
    }

    #[test]
    fn a_key_pressed_while_asking_waits_for_its_next_press() {
        let mut app = app();
        press(&mut app, &[KEYCODE_HELP, KeyCode::KeyA]);
        assert_eq!(read(&mut app), (false, false));
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().release(KEYCODE_HELP);
        press(&mut app, &[]);
        assert_eq!(read(&mut app), (false, false), "help let go, the key still held does nothing");
    }
}
