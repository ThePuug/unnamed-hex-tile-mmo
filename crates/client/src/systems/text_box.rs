//! The text box: what is said and what the fight does, each a log with a
//! sign of its own under it, and the line the player types what it says on. It
//! stands on the world with nothing behind it. Tab shows
//! the other log and Enter opens the line, over the log of what is said and
//! in front of whatever is open: until Enter says it or Escape leaves it,
//! every key is the line's. The menu routes it its keys
//! (`shell::menu::route_keys`). A line said
//! while the other log shows lights its sign and turns to nothing.

use bevy::{
    input::mouse::{MouseScrollUnit, MouseWheel},
    picking::{hover::HoverMap, pointer::PointerId},
    prelude::*,
};
use common_bevy::{
    components::{entity_type::EntityType, name::CharacterName},
    message::{Do, Event as GameEvent, Outcome, Try},
    speech::{self, Line},
};

use crate::{
    components::Viewed,
    plugins::{lettering::{number, Inked, CREAM, GOLD, INK, THREAT}, signs::{sign, Sign}},
    systems::{help::Reader, keycap::keycap, target_frame::called, typing::Stroke, ui::MARGIN},
};

/// How tall the log is at most, six of its lines, and how near the window's middle it
/// reaches, short of the action bar, in px.
const LOG_PX: f32 = 168.0;
const SHORT_PX: f32 = 480.0;
const FOOT_PX: f32 = 14.0;
/// The row under it, and the sign of a log there.
const ROW: f32 = 29.0;
const SIGN_PX: f32 = 20.0;
const FONT_SIZE: f32 = 18.0;
/// The column of a fight's numbers, and how many of a log's last lines are as
/// clear as they come, and how clear the older.
const NUMBER_PX: f32 = 40.0;
const FRESH: usize = 4;
const OLDER: f32 = 0.82;
/// How far one notch of the wheel scrolls.
const NOTCH: f32 = 20.0;
/// How many lines a log keeps, the oldest going first.
const KEPT: usize = 100;

/// How dark it is under the line while it is typed.
const LINE_FILL: f32 = 0.55;
const FAINT: Color = Color::srgb_u8(0x9a, 0x93, 0x7f);

/// One of the box's logs.
#[derive(Clone, Component, Copy, Debug, Default, Eq, PartialEq)]
pub enum Log {
    #[default]
    Fight,
    Said,
}

impl Log {
    const ALL: [Log; 2] = [Log::Fight, Log::Said];

    fn sign(self) -> Sign {
        match self {
            Log::Fight => Sign::Fight,
            Log::Said => Sign::Said,
        }
    }

    fn other(self) -> Log {
        match self {
            Log::Fight => Log::Said,
            Log::Said => Log::Fight,
        }
    }
}

/// What the box shows, and what is typed in it.
#[derive(Debug, Default, PartialEq, Resource)]
pub struct TextBox {
    log: Log,
    /// The line as typed so far, while one is.
    typed: Option<String>,
    /// Whether something was said since the log of it last showed.
    unread: bool,
}

impl TextBox {
    pub fn is_typing(&self) -> bool {
        self.typed.is_some()
    }

    fn show(&mut self, log: Log) {
        self.log = log;
        self.unread &= log != Log::Said;
    }

    /// Reads the keys that show a log and open the line, the world's. The line opens for a character to speak, and not
    /// where the client has none, as while it views another's.
    pub fn open(text_box: &mut ResMut<TextBox>, keys: &mut Reader, speaker: Option<Entity>) {
        if keys.pressed(KeyCode::Tab, "Show the other log") {
            let other = text_box.log.other();
            text_box.show(other);
        }
        if speaker.is_some() && keys.pressed(KeyCode::Enter, "Say something") {
            text_box.typed = Some(String::new());
            text_box.show(Log::Said);
        }
    }

    /// Works the line for a frame: `strokes` typed on it, Enter says it and
    /// Escape leaves it. One that is no line and no command stays, to be put
    /// right. What is said is the `speaker`'s, and with none the line shuts.
    pub fn work(text_box: &mut ResMut<TextBox>, keys: &mut Reader, strokes: &[Stroke], speaker: Option<Entity>, writer: &mut MessageWriter<Try>) {
        let Some(typed) = &text_box.typed else { return };
        let Some(ent) = speaker.filter(|_| !keys.pressed(KeyCode::Escape, "Say nothing")) else {
            text_box.typed = None;
            return;
        };
        if !strokes.is_empty() {
            let mut line = typed.clone();
            strokes.iter().for_each(|&stroke| type_on(&mut line, stroke));
            text_box.typed = Some(line);
        }
        if keys.pressed(KeyCode::Enter, "Say it") | keys.pressed(KeyCode::NumpadEnter, "Say it") {
            let asked = text_box.typed.as_deref().map(asked);
            match asked {
                Some(Asked::Say(line)) => {
                    writer.write(Try { event: GameEvent::Say { ent, line } });
                    text_box.typed = None;
                }
                Some(Asked::Nothing) => text_box.typed = None,
                Some(Asked::Unknown) | None => {}
            }
        }
    }
}

/// `stroke` typed at the end of `line`, which has room for a line said and
/// the command before it.
fn type_on(line: &mut String, stroke: Stroke) {
    match stroke {
        Stroke::Erase => {
            line.pop();
        }
        Stroke::Letter(letter) if line.chars().count() < speech::LETTERS + "/say ".len() => line.push(letter),
        Stroke::Letter(_) => {}
    }
}

/// What a line typed asks for.
#[derive(Debug, PartialEq)]
enum Asked {
    Say(Line),
    Nothing,
    /// A command there is none of, or what cannot be said.
    Unknown,
}

/// What `typed` asks for: a line is said as it is, and one that begins with
/// a stroke is a command, its first word which.
fn asked(typed: &str) -> Asked {
    let typed = typed.trim();
    let said = match typed.strip_prefix('/') {
        None => typed,
        Some(command) => match command.split_once(' ').unwrap_or((command, "")) {
            (say, line) if say.eq_ignore_ascii_case("say") || say.eq_ignore_ascii_case("s") => line.trim(),
            _ => return Asked::Unknown,
        },
    };
    if said.is_empty() {
        return Asked::Nothing;
    }
    Line::new(said).map_or(Asked::Unknown, Asked::Say)
}

/// The place of a log's lines, in the box while it is chosen.
#[derive(Component)]
pub struct Lines(Log);

/// A log's sign.
#[derive(Component)]
pub struct Tab(Log);

/// One line of a log.
#[derive(Component)]
pub struct Entry;

/// The row the line is typed on, and what it shows.
#[derive(Component)]
pub struct TypedRow;
#[derive(Component)]
pub struct TypedText;

/// Builds the box in the bottom left corner.
pub fn setup(mut commands: Commands, camera: Single<Entity, With<IsDefaultUiCamera>>) {
    commands
        .spawn((
            UiTargetCamera(*camera),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(MARGIN),
                right: Val::Percent(50.0),
                margin: UiRect::right(Val::Px(SHORT_PX)),
                bottom: Val::Px(FOOT_PX),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(8.0),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .with_children(|text_box| {
            for log in Log::ALL {
                text_box.spawn((
                    Lines(log),
                    Node { flex_direction: FlexDirection::Column, max_height: Val::Px(LOG_PX), overflow: Overflow::scroll_y(), display: Display::None, ..default() },
                    ScrollPosition::default(),
                ));
            }
            text_box.spawn(Node { height: Val::Px(ROW), flex_shrink: 0.0, align_items: AlignItems::Center, column_gap: Val::Px(8.0), ..default() }).with_children(|row| {
                for log in Log::ALL {
                    row.spawn((Tab(log), sign(log.sign(), SIGN_PX, FAINT)));
                }
                keycap(row, crate::cap!(KeyCode::Tab));
                keycap(row, crate::cap!(KeyCode::Enter));
                // A line longer than the row shows its end
                row.spawn((TypedRow, Node { flex_grow: 1.0, flex_basis: Val::Px(0.0), min_width: Val::Px(0.0), height: Val::Percent(100.0), align_items: AlignItems::Center, justify_content: JustifyContent::FlexEnd, padding: UiRect::horizontal(Val::Px(6.0)), overflow: Overflow::clip(), ..default() }, BackgroundColor(Color::NONE)))
                    .with_child((TypedText, Text::new(""), TextLayout::no_wrap(), TextFont { font_size: FontSize::Px(FONT_SIZE), ..default() }, TextColor(CREAM), Node { margin: UiRect::right(Val::Auto), flex_shrink: 0.0, ..default() }));
            });
        });
}

/// Shows the chosen log, its sign, the sign of one that has something unread, and
/// the line as it is typed.
pub fn draw(
    text_box: Res<TextBox>,
    mut lines: Query<(&Lines, &mut Node)>,
    mut tabs: Query<(&Tab, &mut ImageNode)>,
    mut row: Query<&mut BackgroundColor, With<TypedRow>>,
    mut typed: Query<(&mut Text, &mut TextColor), With<TypedText>>,
) {
    if !text_box.is_changed() {
        return;
    }
    for (Lines(log), mut node) in &mut lines {
        node.display = if *log == text_box.log { Display::Flex } else { Display::None };
    }
    for (Tab(log), mut sign) in &mut tabs {
        sign.color = match log {
            log if *log == text_box.log => GOLD,
            Log::Said if text_box.unread => CREAM,
            _ => FAINT,
        };
    }
    if let Ok(mut fill) = row.single_mut() {
        fill.0 = if text_box.is_typing() { INK.with_alpha(LINE_FILL) } else { Color::NONE };
    }
    if let Ok((mut text, mut colour)) = typed.single_mut() {
        let line = text_box.typed.as_deref();
        text.0 = line.map_or_else(String::new, |line| format!("{line}_"));
        // A command there is none of shows so once it is a whole word
        let unknown = line.is_some_and(|line| line.contains(' ') && asked(line) == Asked::Unknown);
        colour.0 = if unknown { THREAT } else { CREAM };
    }
}

/// How an attack by `who` on `whom` ended, in a few words, `who` or `whom` none
/// where it is the actor the client sees as; none where there is nothing to tell.
fn told(who: Option<&str>, whom: Option<&str>, outcome: Outcome, hurt: bool) -> Option<String> {
    let says = |does: Option<&str>, own: &str, other: &str, to: Option<&str>| match does {
        None => format!("You {own} {}", to.unwrap_or("you")),
        Some(does) => format!("{does} {other} {}", to.unwrap_or("you")),
    };
    match outcome {
        Outcome::Landed if hurt => Some(says(who, "hit", "hits", whom)),
        Outcome::Missed => Some(says(who, "miss", "misses", whom)),
        Outcome::Blocked => Some(says(whom, "block", "blocks", who)),
        Outcome::Interrupted => Some(who.map_or("You are interrupted".to_string(), |who| format!("{who} is interrupted"))),
        Outcome::Landed | Outcome::Cancelled => None,
    }
}

/// Writes each thing said, and each attack as it resolves on someone: its
/// damage where it landed, in a column of its own, and who did what to whom.
pub fn hear(
    mut commands: Commands,
    mut reader: MessageReader<Do>,
    mut text_box: ResMut<TextBox>,
    lines: Query<(Entity, &Lines, Option<&Children>)>,
    actors: Query<(&EntityType, Option<&CharacterName>)>,
    viewed: Query<Entity, With<Viewed>>,
) {
    // Read from the side of the actor the client sees as
    let own = viewed.single().ok();
    let name = |ent| actors.get(ent).map_or("Unknown", |(typ, name)| called(typ, name));
    for Do { event } in reader.read() {
        // None is the actor itself
        let named = |ent: Entity| (own != Some(ent)).then(|| name(ent));
        let (log, took, text, colour) = match event {
            GameEvent::Say { ent, line } => {
                if text_box.log != Log::Said {
                    text_box.unread = true;
                }
                (Log::Said, None, format!("{}: {}", name(*ent), line.as_str()), CREAM)
            }
            GameEvent::Resolved { ent: source, ability, target: Some(target), damage, outcome, .. } => {
                // A rune letting a foe go is no miss
                if *outcome == Outcome::Missed && ability.rune().is_some() {
                    continue;
                }
                let Some(text) = told(named(*source), named(*target), *outcome, *damage > 0.0) else { continue };
                let took = if *outcome == Outcome::Landed { format!("{damage:.0}") } else { "\u{2013}".to_string() };
                (Log::Fight, Some(took), text, if own == Some(*source) { GOLD } else { THREAT })
            }
            GameEvent::Fell { ent, damage } => (Log::Fight, Some(format!("{damage:.0}")), format!("{} fell", named(*ent).unwrap_or("You")), THREAT),
            _ => continue,
        };
        let Some((of, ..)) = lines.iter().find(|(_, lines, _)| lines.0 == log) else { continue };
        commands.entity(of).with_children(|log| {
            log.spawn((Entry, Node { flex_shrink: 0.0, column_gap: Val::Px(10.0), align_items: AlignItems::Baseline, min_height: Val::Px(LOG_PX / 6.0), ..default() })).with_children(|line| {
                if let Some(took) = took {
                    line.spawn(Node { width: Val::Px(NUMBER_PX), flex_shrink: 0.0, justify_content: JustifyContent::FlexEnd, ..default() })
                        .with_child((Text::new(took), number(FONT_SIZE + 2.0), TextColor(colour), Inked));
                }
                line.spawn((Text::new(text), TextFont { font_size: FontSize::Px(FONT_SIZE), ..default() }, TextColor(CREAM), Inked));
            });
        });
    }
    for entries in lines.iter().filter_map(|(.., entries)| entries) {
        for &oldest in &entries[..entries.len().saturating_sub(KEPT)] {
            commands.entity(oldest).try_despawn();
        }
    }
}

/// Has the older lines of a log stand back a little as one is added.
pub fn fade(added: Query<&ChildOf, Added<Entry>>, logs: Query<&Children, With<Lines>>, parts: Query<&Children>, mut words: Query<&mut TextColor>) {
    for log in added.iter().filter_map(|entry| logs.get(entry.parent()).ok()) {
        for old in log.iter().rev().skip(FRESH) {
            for part in parts.iter_descendants(old) {
                if let Ok(mut colour) = words.get_mut(part) {
                    let faded = colour.0.with_alpha(OLDER);
                    colour.set_if_neq(TextColor(faded));
                }
            }
        }
    }
}

/// Scrolls the log that shows by the wheel, while the pointer is over the
/// box, and down to the newest line as one is added.
pub fn scroll(
    mut wheel: MessageReader<MouseWheel>,
    text_box: Res<TextBox>,
    mut lines: Query<(Entity, &Lines, &mut ScrollPosition, &ComputedNode)>,
    added: Query<&ChildOf, Added<Entry>>,
    hover: Res<HoverMap>,
    parents: Query<&ChildOf>,
) {
    let turned: f32 = wheel.read().map(|wheel| if wheel.unit == MouseScrollUnit::Line { wheel.y * NOTCH } else { wheel.y }).sum();
    for (ent, of, mut at, node) in &mut lines {
        if added.iter().any(|entry| entry.parent() == ent) {
            at.y = f32::MAX;
            continue;
        }
        let over = || hover.get(&PointerId::Mouse).is_some_and(|hits| hits.keys().any(|&hit| hit == ent || parents.iter_ancestors(hit).any(|above| above == ent)));
        if turned == 0.0 || of.0 != text_box.log || !over() {
            continue;
        }
        let most = ((node.content_size().y - node.size().y) * node.inverse_scale_factor()).max(0.0);
        at.y = (at.y.min(most) - turned).clamp(0.0, most);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn say(line: &str) -> Asked {
        Asked::Say(Line::new(line).unwrap())
    }

    #[test]
    fn a_line_is_said_and_a_command_does_what_it_names() {
        for (typed, asks) in [
            ("hello there", say("hello there")),
            ("/say hello there", say("hello there")),
            ("/SAY  hi", say("hi")),
            ("/s hi", say("hi")),
            ("", Asked::Nothing),
            ("   ", Asked::Nothing),
            ("/say", Asked::Nothing),
            ("/dance", Asked::Unknown),
            ("/saying it", Asked::Unknown),
        ] {
            assert_eq!(asked(typed), asks, "{typed:?}");
        }
    }

    #[test]
    fn a_line_has_room_for_all_that_may_be_said() {
        let mut line = String::from("/say ");
        (0..2 * speech::LETTERS).for_each(|_| type_on(&mut line, Stroke::Letter('ж')));
        assert!(matches!(asked(&line), Asked::Say(_)));
        type_on(&mut line, Stroke::Erase);
        assert_eq!(line.chars().count(), "/say ".len() + speech::LETTERS - 1);
    }

    #[test]
    fn a_fight_is_told_from_the_side_of_who_sees_it() {
        let dog = Some("Wild Dog");
        for (who, whom, outcome, says) in [
            (None, dog, Outcome::Landed, "You hit Wild Dog"),
            (dog, None, Outcome::Landed, "Wild Dog hits you"),
            (dog, None, Outcome::Missed, "Wild Dog misses you"),
            (dog, None, Outcome::Blocked, "You block Wild Dog"),
            (None, dog, Outcome::Blocked, "Wild Dog blocks you"),
            (None, dog, Outcome::Interrupted, "You are interrupted"),
        ] {
            assert_eq!(told(who, whom, outcome, true).as_deref(), Some(says));
        }
        assert_eq!(told(None, dog, Outcome::Landed, false), None, "what took nothing is no blow to tell of");
    }

    /// Something said while the fight shows lights its tab until it shows.
    #[test]
    fn what_was_said_is_unread_until_its_log_shows() {
        let mut text_box = TextBox { unread: true, ..default() };
        text_box.show(Log::Fight);
        assert!(text_box.unread);
        text_box.show(Log::Said);
        assert!(!text_box.unread);
    }

    /// What each system takes, it may take together.
    #[test]
    fn its_systems_run() {
        let mut world = World::new();
        IntoSystem::into_system(draw).initialize(&mut world);
        IntoSystem::into_system(hear).initialize(&mut world);
        IntoSystem::into_system(scroll).initialize(&mut world);
        IntoSystem::into_system(crate::systems::nameplate::update).initialize(&mut world);
    }
}
