//! The text box: what is said and what the fight does, each a log under a
//! tab of its own, and the line the player types what it says on. Tab shows
//! the other log and Enter opens the line, over the log of what is said and
//! in front of whatever is open: until Enter says it or Escape leaves it,
//! every key is the line's. The menu routes it its keys
//! (`shell::menu::route_keys`). A line said
//! while the other log shows lights its tab and turns to nothing.

use bevy::{
    input::mouse::{MouseScrollUnit, MouseWheel},
    picking::{hover::HoverMap, pointer::PointerId},
    prelude::*,
};
use chrono::Local as Clock;
use common_bevy::{
    components::{entity_type::EntityType, name::CharacterName},
    message::{Do, Event as GameEvent, Outcome, Try},
    speech::{self, Line},
};

use crate::{
    components::Viewed,
    systems::{help::Reader, keycap::keycap, target_frame::{called, NAME_FONT}, typing::Stroke},
};

// The font's signs, by the names it gives them.
const SAID: &str = "\u{F0B79}"; // md-chat
const FIGHT: &str = "\u{F0787}"; // md-sword_cross

const WIDTH: f32 = 400.0;
const HEIGHT: f32 = 270.0;
pub const MARGIN: f32 = 10.0;
pub const PADDING: f32 = 8.0;
const ROW: f32 = 24.0;
const FONT_SIZE: f32 = 12.0;
/// How far one notch of the wheel scrolls.
const NOTCH: f32 = 20.0;
/// How many lines a log keeps, the oldest going first.
const KEPT: usize = 100;
/// How much of a long line shows as it is typed: its end, as many of the
/// font's letters as the row has room for.
const SHOWN: usize = 52;

pub const FILL: Color = Color::srgba(0.1, 0.1, 0.1, 0.85);
const LINE_FILL: Color = Color::srgba(0.0, 0.0, 0.0, 0.5);
const PLAIN: Color = Color::srgb(0.9, 0.9, 0.9);
const FAINT: Color = Color::srgb(0.45, 0.45, 0.45);
const LIT: Color = Color::srgb(1.0, 0.9, 0.6);
const CHOSEN: Color = Color::srgb(0.85, 0.65, 0.13);
const REFUSED: Color = Color::srgb(0.9, 0.35, 0.3);
/// A blow the player deals, and any other.
const DEALT: Color = Color::srgb(1.0, 0.3, 0.3);
const TAKEN: Color = Color::srgb(1.0, 0.6, 0.0);

/// One of the box's logs.
#[derive(Clone, Component, Copy, Debug, Default, Eq, PartialEq)]
pub enum Log {
    #[default]
    Fight,
    Said,
}

impl Log {
    const ALL: [Log; 2] = [Log::Fight, Log::Said];

    fn sign(self) -> &'static str {
        match self {
            Log::Fight => FIGHT,
            Log::Said => SAID,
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

/// The place of a log's lines, in the box while its tab is chosen.
#[derive(Component)]
pub struct Lines(Log);

/// A log's tab, and its sign.
#[derive(Component)]
pub struct Tab(Log);
#[derive(Component)]
pub struct TabSign(Log);

/// One line of a log.
#[derive(Component)]
pub struct Entry;

/// The row the line is typed on, and what it shows.
#[derive(Component)]
pub struct TypedRow;
#[derive(Component)]
pub struct TypedText;

/// Builds the box in the bottom left corner.
pub fn setup(mut commands: Commands, camera: Single<Entity, With<IsDefaultUiCamera>>, assets: Res<AssetServer>) {
    let font: Handle<Font> = assets.load(NAME_FONT);
    let text = |size: f32, colour: Color| (TextFont { font: font.clone().into(), font_size: FontSize::Px(size), ..default() }, TextColor(colour));
    let row = || Node { height: Val::Px(ROW), flex_shrink: 0.0, align_items: AlignItems::Center, column_gap: Val::Px(6.0), ..default() };
    commands
        .spawn((
            UiTargetCamera(*camera),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Px(WIDTH),
                height: Val::Px(HEIGHT),
                left: Val::Px(MARGIN),
                bottom: Val::Px(MARGIN),
                padding: UiRect::all(Val::Px(PADDING)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                border_radius: BorderRadius::all(Val::Px(4.0)),
                ..default()
            },
            BackgroundColor(FILL),
        ))
        .with_children(|text_box| {
            text_box.spawn(row()).with_children(|tabs| {
                for log in Log::ALL {
                    tabs.spawn((
                        Tab(log),
                        Node { width: Val::Px(44.0), height: Val::Px(ROW), justify_content: JustifyContent::Center, align_items: AlignItems::Center, border: UiRect::bottom(Val::Px(2.0)), ..default() },
                        BorderColor::all(Color::NONE),
                    ))
                    .with_child((TabSign(log), Text::new(log.sign()), text(16.0, FAINT)));
                }
                keycap(tabs, crate::cap!(KeyCode::Tab));
            });
            for log in Log::ALL {
                text_box.spawn((
                    Lines(log),
                    Node { flex_direction: FlexDirection::Column, flex_grow: 1.0, flex_basis: Val::Px(0.0), min_height: Val::Px(0.0), overflow: Overflow::scroll_y(), display: Display::None, ..default() },
                    ScrollPosition::default(),
                ));
            }
            text_box.spawn((TypedRow, Node { padding: UiRect::horizontal(Val::Px(6.0)), border_radius: BorderRadius::all(Val::Px(3.0)), overflow: Overflow::clip(), ..row() }, BackgroundColor(Color::NONE))).with_children(|line| {
                keycap(line, crate::cap!(KeyCode::Enter));
                line.spawn((TypedText, Text::new(""), TextLayout::no_wrap(), text(FONT_SIZE + 1.0, PLAIN)));
            });
        });
}

/// Shows the chosen log, its tab, a tab that has something unread, and the
/// line as it is typed.
pub fn draw(
    text_box: Res<TextBox>,
    mut lines: Query<(&Lines, &mut Node)>,
    mut tabs: Query<(&Tab, &mut BorderColor)>,
    mut signs: Query<(&TabSign, &mut TextColor), Without<TypedText>>,
    mut row: Query<&mut BackgroundColor, With<TypedRow>>,
    mut typed: Query<(&mut Text, &mut TextColor), With<TypedText>>,
) {
    if !text_box.is_changed() {
        return;
    }
    for (Lines(log), mut node) in &mut lines {
        node.display = if *log == text_box.log { Display::Flex } else { Display::None };
    }
    for (Tab(log), mut border) in &mut tabs {
        *border = BorderColor::all(if *log == text_box.log { CHOSEN } else { Color::NONE });
    }
    for (TabSign(log), mut colour) in &mut signs {
        colour.0 = match log {
            log if *log == text_box.log => PLAIN,
            Log::Said if text_box.unread => LIT,
            _ => FAINT,
        };
    }
    if let Ok(mut fill) = row.single_mut() {
        fill.0 = if text_box.is_typing() { LINE_FILL } else { Color::NONE };
    }
    if let Ok((mut text, mut colour)) = typed.single_mut() {
        let line = text_box.typed.as_deref();
        text.0 = line.map_or_else(String::new, |line| format!("{}_", end(line)));
        // A command there is none of shows so once it is a whole word
        let unknown = line.is_some_and(|line| line.contains(' ') && asked(line) == Asked::Unknown);
        colour.0 = if unknown { REFUSED } else { PLAIN };
    }
}

/// The last of `line`, as much as the row shows.
fn end(line: &str) -> &str {
    let over = line.chars().count().saturating_sub(SHOWN);
    line.char_indices().nth(over).map_or("", |(at, _)| &line[at..])
}

/// Writes each thing said, and each attack as it resolves on someone: its
/// damage where it landed, else how it ended.
pub fn hear(
    mut commands: Commands,
    mut reader: MessageReader<Do>,
    mut text_box: ResMut<TextBox>,
    lines: Query<(Entity, &Lines, Option<&Children>)>,
    actors: Query<(&EntityType, Option<&CharacterName>)>,
    viewed: Query<Entity, With<Viewed>>,
    assets: Res<AssetServer>,
) {
    // Read from the side of the actor the client sees as
    let own = viewed.single().ok();
    let name = |ent| actors.get(ent).map_or("Unknown", |(typ, name)| called(typ, name));
    for Do { event } in reader.read() {
        let (log, text, colour) = match event {
            GameEvent::Say { ent, line } => {
                if text_box.log != Log::Said {
                    text_box.unread = true;
                }
                (Log::Said, format!("{}: {}", name(*ent), line.as_str()), PLAIN)
            }
            GameEvent::Resolved { ent: source, ability, target: Some(target), damage, outcome, .. } => {
                // A rune letting a foe go is no miss
                let ended = match outcome {
                    Outcome::Landed if *damage > 0.0 => format!("{damage:.0} dmg"),
                    Outcome::Blocked => "blocked".to_string(),
                    Outcome::Missed if ability.rune().is_none() => "missed".to_string(),
                    Outcome::Interrupted => "interrupted".to_string(),
                    Outcome::Landed | Outcome::Missed | Outcome::Cancelled => continue,
                };
                (Log::Fight, format!("{} → {}: {ended}", name(*source), name(*target)), if own == Some(*source) { DEALT } else { TAKEN })
            }
            GameEvent::Fell { ent, damage } => (Log::Fight, format!("{} fell: {damage:.0} dmg", name(*ent)), TAKEN),
            _ => continue,
        };
        let Some((of, ..)) = lines.iter().find(|(_, lines, _)| lines.0 == log) else { continue };
        let entry = (
            Entry,
            Node { flex_shrink: 0.0, ..default() },
            Text::new(format!("[{}] {text}", Clock::now().format("%H:%M:%S"))),
            TextFont { font: assets.load(NAME_FONT).into(), font_size: FontSize::Px(FONT_SIZE), ..default() },
            TextColor(colour),
        );
        commands.entity(of).with_child(entry);
    }
    for entries in lines.iter().filter_map(|(.., entries)| entries) {
        for &oldest in &entries[..entries.len().saturating_sub(KEPT)] {
            commands.entity(oldest).try_despawn();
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
        assert_eq!(end(&line).chars().count(), SHOWN);
        type_on(&mut line, Stroke::Erase);
        assert_eq!(line.chars().count(), "/say ".len() + speech::LETTERS - 1);
        assert_eq!((end("hi"), end("")), ("hi", ""));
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
