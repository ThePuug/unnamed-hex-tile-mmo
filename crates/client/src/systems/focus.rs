//! Who has a key: whatever is open over the world, front to back. A press is
//! tried on each in turn, the first that takes the key has it, and the world
//! has what none takes. Every read of a key asks this first (`help::Reader`),
//! so which system reads first decides nothing.
//!
//! The order is settled once a frame, before anything reads a key
//! ([`track`]), and holds for all of it: a panel shut by a press still has
//! that press, and one opened by it has none until the next frame.

use bevy::prelude::*;

use crate::{
    plugins::{
        console::DevConsole,
        settings::SettingsPanel,
        shell::{creator::Creator, credits::CreditsPanel, menu::GameMenu, Stage},
    },
    systems::{
        action_bar, building::BuildPanel, character_panel::CharacterPanelState, drop_panel::DropChoice, gathering::LootWindow, input, lock,
        text_box::TextBox,
    },
};

/// The key that opens the dev console and shuts it.
pub const KEYCODE_CONSOLE: KeyCode = KeyCode::NumpadDivide;

/// What may be open over the world.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Character,
    Loot,
    Drop,
    Build,
    Settler,
    Chart,
    Store,
    Planning,
    /// The line being typed in the text box
    Line,
    /// The choices of a screen: the menu over the world, and the only thing
    /// there is where no world is
    Menu,
    Creator,
    Credits,
    Settings,
    /// The dev console
    Console,
}

impl Panel {
    /// How far to the front it stands: of two alike, the one opened last is
    /// before the other.
    fn stands(self) -> u8 {
        match self {
            Panel::Line => 3,
            Panel::Console => 2,
            Panel::Menu | Panel::Creator | Panel::Credits | Panel::Settings => 1,
            _ => 0,
        }
    }
}

/// The keys one takes from all behind it, whether or not it does anything
/// with them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Takes {
    /// The numpad, which works a panel, and Escape, which leaves it
    Numpad,
    /// Those and the skill bar's: a skill picked is put on one
    Bar,
    /// Those and all the character moves and fights by
    Played,
    /// All but the console's, which opens over any screen
    Screen,
    /// All there are
    Every,
}

impl Takes {
    fn has(self, key: KeyCode) -> bool {
        use KeyCode::*;
        let numpad = || {
            matches!(
                key,
                Numpad0 | Numpad1 | Numpad2 | Numpad3 | Numpad4 | Numpad5 | Numpad6 | Numpad7 | Numpad8 | Numpad9
                    | NumpadAdd | NumpadSubtract | NumpadMultiply | NumpadDivide | NumpadDecimal | NumpadEnter | Escape
            )
        };
        let bar = || action_bar::KEYS.contains(&key);
        match self {
            Takes::Numpad => numpad(),
            Takes::Bar => numpad() || bar(),
            Takes::Played => numpad() || bar() || key == lock::KEYCODE_LOCK || input::plays(key),
            Takes::Screen => key != KEYCODE_CONSOLE,
            Takes::Every => true,
        }
    }
}

/// What is open, back to front, each with the keys it takes.
#[derive(Resource, Default, Debug)]
pub struct Focus(Vec<(Panel, Takes)>);

impl Focus {
    /// Whether nothing is open over the world.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether a press of `key` comes to `panel`, or with none to the world:
    /// nothing before it takes the key. One that is not open has no key.
    pub fn reaches(&self, panel: Option<Panel>, key: KeyCode) -> bool {
        for &(open, takes) in self.0.iter().rev() {
            if Some(open) == panel {
                return true;
            }
            if takes.has(key) {
                return false;
            }
        }
        panel.is_none()
    }

    /// Has `panel` stand open with the keys it `takes`, or shut: opened, it
    /// goes before those it stands level with, and it keeps its place while
    /// it is open.
    pub(crate) fn set(&mut self, panel: Panel, takes: Option<Takes>) {
        let at = self.0.iter().position(|&(open, _)| open == panel);
        match (at, takes) {
            (Some(at), Some(takes)) => self.0[at].1 = takes,
            (Some(at), None) => drop(self.0.remove(at)),
            (None, Some(takes)) => {
                let at = self.0.partition_point(|(open, _)| open.stands() <= panel.stands());
                self.0.insert(at, (panel, takes));
            }
            (None, None) => {}
        }
    }
}

/// Settles the order for the frame, from what is open now.
#[allow(clippy::too_many_arguments)]
pub fn track(
    stage: Res<State<Stage>>,
    console: Res<DevConsole>,
    (menu, settings, credits, creator): (Res<GameMenu>, Res<SettingsPanel>, Res<CreditsPanel>, Res<Creator>),
    text_box: Res<TextBox>,
    state: Res<CharacterPanelState>,
    window: Res<LootWindow>,
    choice: Res<DropChoice>,
    build: Res<BuildPanel>,
    hailed: Res<crate::systems::settlers::Hailed>,
    reading: Res<crate::systems::chart::Reading>,
    loading: Res<crate::systems::settlers::Loading>,
    planning: Res<crate::systems::planning::Planning>,
    mut focus: ResMut<Focus>,
) {
    let focus = focus.bypass_change_detection();
    let mut open = |panel: Panel, open: bool, takes: Takes| focus.set(panel, open.then_some(takes));
    open(Panel::Chart, reading.open(), Takes::Numpad);
    open(Panel::Settler, hailed.said.is_some(), Takes::Numpad);
    open(Panel::Character, state.visible, if state.placing().is_some() { Takes::Bar } else { Takes::Numpad });
    open(Panel::Loot, window.cells.is_some(), Takes::Numpad);
    open(Panel::Drop, choice.0.is_some(), Takes::Numpad);
    open(Panel::Build, build.open, Takes::Numpad);
    open(Panel::Store, loading.0.is_some(), Takes::Numpad);
    // Its cursor has the arrows
    open(Panel::Planning, planning.open(), Takes::Played);
    let playing = *stage.get() == Stage::Playing;
    open(Panel::Menu, menu.open || !playing, Takes::Screen);
    open(Panel::Creator, creator.is_open(), Takes::Screen);
    open(Panel::Credits, credits.open, Takes::Screen);
    open(Panel::Settings, settings.open, Takes::Screen);
    open(Panel::Console, console.visible, if console.current_menu.is_typed() { Takes::Every } else { Takes::Numpad });
    open(Panel::Line, playing && text_box.is_typing(), Takes::Every);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opened(panels: &[(Panel, Takes)]) -> Focus {
        let mut focus = Focus::default();
        for &(panel, takes) in panels {
            focus.set(panel, Some(takes));
        }
        focus
    }

    /// Who has `key` of what is open, None where it is the world's.
    fn has(focus: &Focus, key: KeyCode) -> Vec<Option<Panel>> {
        let all = focus.0.iter().map(|&(panel, _)| Some(panel)).chain([None]);
        all.filter(|&panel| focus.reaches(panel, key)).collect()
    }

    /// The panel opened last has the numpad; shut, the one under it has it
    /// again; and one already open does not come to the front by staying so.
    #[test]
    fn the_last_opened_panel_has_the_numpad() {
        let mut focus = opened(&[(Panel::Character, Takes::Numpad)]);
        let first = |focus: &Focus| has(focus, KeyCode::Numpad1)[0];
        assert_eq!(first(&focus), Some(Panel::Character));
        focus.set(Panel::Loot, Some(Takes::Numpad));
        assert_eq!(has(&focus, KeyCode::Numpad1), [Some(Panel::Loot)], "and no other has it, nor the world");
        focus.set(Panel::Character, Some(Takes::Numpad));
        assert_eq!(first(&focus), Some(Panel::Loot));
        focus.set(Panel::Loot, None);
        assert_eq!(first(&focus), Some(Panel::Character));
        focus.set(Panel::Character, None);
        assert_eq!(has(&focus, KeyCode::Numpad1), [None], "with nothing open it is the world's");
    }

    /// A key a panel does not take goes on to what is behind it, one at a
    /// time, and to the world past them all.
    #[test]
    fn a_key_goes_back_until_one_takes_it() {
        let focus = opened(&[(Panel::Planning, Takes::Played), (Panel::Character, Takes::Numpad)]);
        assert_eq!(has(&focus, KeyCode::Numpad4), [Some(Panel::Character)]);
        assert!(has(&focus, KeyCode::ArrowUp).contains(&Some(Panel::Planning)), "past the panel before it");
        assert!(!focus.reaches(None, KeyCode::ArrowUp), "and no further");
        assert!(focus.reaches(None, KeyCode::KeyG), "which neither takes");
    }

    /// The line stands before the console, that before the screens and they
    /// before the panels, whichever opened last.
    #[test]
    fn what_stands_in_front_does_so_whenever_it_opened() {
        let mut focus = opened(&[
            (Panel::Line, Takes::Every),
            (Panel::Console, Takes::Numpad),
            (Panel::Menu, Takes::Screen),
            (Panel::Loot, Takes::Numpad),
        ]);
        for panel in [Panel::Line, Panel::Console, Panel::Menu, Panel::Loot] {
            assert_eq!(has(&focus, KeyCode::Escape), [Some(panel)]);
            focus.set(panel, None);
        }
        assert_eq!(has(&focus, KeyCode::Escape), [None]);
    }

    /// While a line is typed every key is its, the numpad and the arrows with
    /// the letters, whatever is open behind it.
    #[test]
    fn the_line_typed_has_every_key() {
        let focus = opened(&[(Panel::Character, Takes::Numpad), (Panel::Console, Takes::Numpad), (Panel::Line, Takes::Every)]);
        for key in [KeyCode::KeyG, KeyCode::Numpad1, KeyCode::ArrowUp, KeyCode::Enter, KeyCode::Escape, KEYCODE_CONSOLE] {
            assert_eq!(has(&focus, key), [Some(Panel::Line)], "{key:?}");
        }
    }

    /// The console's key opens it over any screen, and over no panel, whose
    /// numpad it is on.
    #[test]
    fn the_console_opens_over_a_screen_and_no_panel() {
        assert!(opened(&[(Panel::Menu, Takes::Screen)]).reaches(None, KEYCODE_CONSOLE));
        assert!(!opened(&[(Panel::Character, Takes::Numpad)]).reaches(None, KEYCODE_CONSOLE));
    }

    /// While a skill is picked the bar's keys put it there, and use none.
    #[test]
    fn a_skill_picked_has_the_bars_keys() {
        let mut focus = opened(&[(Panel::Character, Takes::Numpad)]);
        assert!(focus.reaches(None, action_bar::KEYS[0]));
        focus.set(Panel::Character, Some(Takes::Bar));
        assert!(!focus.reaches(None, action_bar::KEYS[0]));
    }

    #[test]
    fn one_that_is_not_open_has_no_key() {
        assert!(!Focus::default().reaches(Some(Panel::Loot), KeyCode::Numpad1));
    }
}
