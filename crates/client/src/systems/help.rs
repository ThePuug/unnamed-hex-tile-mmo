//! How the client reads a key: every press a player makes is read through
//! [`Keys`], as the panel or the world whose key it is, with what it does, and
//! comes only where nothing in front takes it (`focus`). While
//! [`KEYCODE_HELP`] is held a press acts
//! on nothing; what each reader would have done with it shows beside the
//! cap that names the key, or at one shared spot where none does. The
//! dev console reads raw `ButtonInput`, and has no help. The
//! same tooltip shows what a [`Describes`] node says while the pointer
//! rests on it and no key is asked about.

use std::{borrow::Cow, collections::HashSet};

use bevy::{diagnostic::FrameCount, ecs::system::SystemParam, picking::{hover::HoverMap, pointer::PointerId}, prelude::*, window::PrimaryWindow};

use crate::{plugins::shell::creator::Creator, systems::{focus::{Focus, Panel}, gathering::KEYCODE_CLOSE, keycap::Names, text_box::TextBox}};

/// The key held to ask what the others do.
pub const KEYCODE_HELP: KeyCode = KeyCode::AltRight;

/// What help says of itself, until a key is asked about.
const ASKING: &str = "Press a key to see what it does";

/// Room between a tooltip and the cap it stands over, and the screen's edge.
const GAP_PX: f32 = 6.0;
/// The shared spot's height over the screen's bottom, for keys no cap names:
/// over the action bar and what stands on it, in hundredths of the window's.
const SHARED_VH: f32 = 20.0;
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
}

/// The keyboard as a player works it, read as one of what is open
/// ([`Self::of`]) or as the world behind it all ([`Self::world`]).
#[derive(SystemParam)]
pub struct Keys<'w> {
    input: Res<'w, ButtonInput<KeyCode>>,
    help: ResMut<'w, Help>,
    frame: Res<'w, FrameCount>,
    focus: Res<'w, Focus>,
}

impl Keys<'_> {
    /// The keys `panel` has.
    pub fn of(&mut self, panel: Panel) -> Reader<'_> {
        self.read_as(Some(panel))
    }

    /// The keys nothing open takes.
    pub fn world(&mut self) -> Reader<'_> {
        self.read_as(None)
    }

    fn read_as(&mut self, panel: Option<Panel>) -> Reader<'_> {
        Reader { input: &self.input, help: self.help.reborrow(), frame: self.frame.0, focus: &self.focus, panel }
    }

    /// Whether help is held, and keys pressed say what they do.
    pub fn are_asked_about(&self) -> bool {
        self.input.pressed(KEYCODE_HELP)
    }
}

/// The keys as one reader has them. Each read names what the key does: while
/// help is held, a press made then does nothing and says so instead. A key
/// taken in front of this reader is not down to it, and it says nothing of it.
pub struct Reader<'a> {
    input: &'a ButtonInput<KeyCode>,
    help: Mut<'a, Help>,
    frame: u32,
    focus: &'a Focus,
    panel: Option<Panel>,
}

impl Reader<'_> {
    /// Whether a press of `key` comes to this reader.
    pub fn has(&self, key: KeyCode) -> bool {
        self.focus.reaches(self.panel, key)
    }

    /// Whether `key` went down this frame, to do what `does` says.
    pub fn pressed(&mut self, key: KeyCode, does: impl Into<Cow<'static, str>>) -> bool {
        if !self.input.just_pressed(key) || !self.has(key) {
            return false;
        }
        if self.are_asked_about() {
            self.ask(key, does.into());
            return false;
        }
        true
    }

    /// Whether a panel is left by a step, doing what `does` says: by
    /// [`KEYCODE_CLOSE`] or by Escape, whichever went down. Read once a
    /// frame, for whatever of the panel's own is innermost: a choice let go,
    /// then the panel shut.
    pub fn back(&mut self, does: &'static str) -> bool {
        self.pressed(KEYCODE_CLOSE, does) | self.pressed(KeyCode::Escape, does)
    }

    /// Whether `key` is held, doing what `does` says while it is. A key
    /// held since before help was asked keeps acting; one pressed while it
    /// was does nothing until it is pressed again.
    pub fn held(&mut self, key: KeyCode, does: impl Into<Cow<'static, str>>) -> bool {
        if !self.has(key) {
            return false;
        }
        if self.input.just_pressed(key) && self.are_asked_about() {
            self.ask(key, does.into());
        }
        !self.help.spent.contains(&key) && self.input.pressed(key)
    }

    /// Whether `key` is down beside another whose press asks: it does what
    /// that one says, and help says nothing of it.
    pub fn is_down(&self, key: KeyCode) -> bool {
        self.has(key) && self.input.pressed(key) && !self.help.spent.contains(&key)
    }

    /// Whether `key` was let go this frame, whatever has opened since it
    /// went down. Letting go says nothing of its own: it ends what the key's
    /// press or hold said it does, and a key pressed while help was asked
    /// began nothing to end.
    pub fn released(&self, key: KeyCode) -> bool {
        self.input.just_released(key) && !self.help.spent.contains(&key)
    }

    /// Whether help is held, and keys pressed say what they do.
    pub fn are_asked_about(&self) -> bool {
        self.input.pressed(KEYCODE_HELP)
    }

    /// Notes what `key` does, beside what other readers said of it this
    /// frame.
    fn ask(&mut self, key: KeyCode, does: Cow<'static, str>) {
        let frame = self.frame;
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
    (text_box, creator): (Res<TextBox>, Res<Creator>),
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
        None if input.pressed(KEYCODE_HELP) && !text_box.is_typing() && !creator.is_typing() => (ASKING.to_owned(), cap_of(KEYCODE_HELP)),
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
        None => ((screen.x - wide) / 2.0, screen.y * SHARED_VH / 100.0),
    };
    let (left, bottom) = (Val::Px(left.clamp(GAP_PX, (screen.x - wide - GAP_PX).max(GAP_PX))), Val::Px(bottom));
    if node.left != left || node.bottom != bottom {
        (node.left, node.bottom) = (left, bottom);
    }
    visibility.set_if_neq(Visibility::Visible);
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use crate::systems::focus::Takes;

    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>().init_resource::<Help>().init_resource::<FrameCount>().init_resource::<Focus>();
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
            .run_system_once(|mut keys: Keys| {
                let mut keys = keys.world();
                (keys.pressed(KeyCode::KeyG, "Gather"), keys.held(KeyCode::KeyA, "Move"))
            })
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
        let released = |app: &mut App| app.world_mut().run_system_once(|mut keys: Keys| keys.world().released(KeyCode::KeyA)).unwrap();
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

    /// One press leaves one thing: 0 and Escape both leave the panel in
    /// front by a step, whichever system reads first, and what is behind it
    /// stays.
    #[test]
    fn a_panel_is_left_by_one_press_which_nothing_behind_it_sees() {
        let mut app = app();
        app.world_mut().resource_mut::<Focus>().set(Panel::Character, Some(Takes::Numpad));
        app.world_mut().resource_mut::<Focus>().set(Panel::Loot, Some(Takes::Numpad));
        let back = |app: &mut App, panel: Panel| app.world_mut().run_system_once(move |mut keys: Keys| keys.of(panel).back("Close")).unwrap();
        for key in [KEYCODE_CLOSE, KeyCode::Escape] {
            press(&mut app, &[key]);
            assert!(!back(&mut app, Panel::Character), "{key:?} does not leave the one behind");
            assert!(back(&mut app, Panel::Loot), "and leaves the one in front");
            app.world_mut().resource_mut::<ButtonInput<KeyCode>>().release(key);
        }
        app.world_mut().resource_mut::<Focus>().set(Panel::Line, Some(Takes::Every));
        press(&mut app, &[KeyCode::Escape]);
        assert!(!back(&mut app, Panel::Loot), "the line typed is over the panel");
    }

    /// While text is typed a letter is a letter, and nothing else; and a key
    /// let go ends what it began, whatever was opened meanwhile.
    #[test]
    fn a_key_taken_in_front_is_not_down_to_what_is_behind() {
        let mut app = app();
        app.world_mut().resource_mut::<Focus>().set(Panel::Line, Some(Takes::Every));
        press(&mut app, &[KeyCode::KeyG, KeyCode::KeyA]);
        assert_eq!(read(&mut app), (false, false));
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().release(KeyCode::KeyA);
        assert!(app.world_mut().run_system_once(|mut keys: Keys| keys.world().released(KeyCode::KeyA)).unwrap());
        app.world_mut().resource_mut::<ButtonInput<KeyCode>>().release(KeyCode::KeyG);
        app.world_mut().resource_mut::<Focus>().set(Panel::Line, None);
        press(&mut app, &[KeyCode::KeyG, KeyCode::KeyA]);
        assert_eq!(read(&mut app), (true, true));
    }

    /// Help says what a press would do of the one it would come to alone.
    #[test]
    fn help_says_nothing_of_a_key_for_what_is_behind() {
        let mut app = app();
        app.world_mut().resource_mut::<Focus>().set(Panel::Loot, Some(Takes::Numpad));
        press(&mut app, &[KEYCODE_HELP, KEYCODE_CLOSE]);
        app.world_mut()
            .run_system_once(|mut keys: Keys| {
                keys.world().pressed(KEYCODE_CLOSE, "Jump");
                keys.of(Panel::Loot).back("Close");
            })
            .unwrap();
        let said = app.world().resource::<Help>().asked.clone().map(|(.., said)| said);
        assert_eq!(said, Some(vec![Cow::from("Close")]));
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
