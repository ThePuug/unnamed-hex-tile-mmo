use bevy::prelude::*;
use bevy::input::mouse::{MouseWheel, MouseScrollUnit};
use bevy::picking::pointer::PointerId;
use bevy::picking::hover::HoverMap;
use chrono::Local;

use crate::components::{CombatLogContent, CombatLogEntry, CombatLogPanel};
use crate::systems::target_frame::{called, NAME_FONT};
use common_bevy::components::{entity_type::EntityType, name::CharacterName};

const PANEL_WIDTH: f32 = 400.0;
const PANEL_HEIGHT: f32 = 250.0;
const PANEL_MARGIN: f32 = 10.0;
const FONT_SIZE: f32 = 12.0;
const MAX_ENTRIES: usize = 50;
const LINE_HEIGHT: f32 = 20.0; // Pixels per line scroll (for MouseScrollUnit::Line)

/// Setup combat log panel in bottom-left corner
/// Creates a scrollable panel that will display timestamped combat events
pub fn setup(
    mut commands: Commands,
    query: Query<Entity, With<IsDefaultUiCamera>>,
) {
    let camera = query.single().expect("query did not return exactly one result");

    // Combat log panel - bottom-left corner with vertical scrolling
    commands.spawn((
        UiTargetCamera(camera),
        Node {
            position_type: PositionType::Absolute,
            width: Val::Px(PANEL_WIDTH),
            height: Val::Px(PANEL_HEIGHT),
            left: Val::Px(PANEL_MARGIN),
            bottom: Val::Px(PANEL_MARGIN),
            padding: UiRect::all(Val::Px(10.)),
            flex_direction: FlexDirection::Column,
            overflow: Overflow::scroll_y(),
            border_radius: BorderRadius::all(Val::Px(4.)),
            ..default()
        },
        BackgroundColor(Color::srgba(0.1, 0.1, 0.1, 0.85)),
        BorderColor::all(Color::srgba(0.5, 0.5, 0.5, 0.8)),
        ScrollPosition::default(),
        CombatLogPanel,
    ))
    .with_children(|parent| {
        // Scrollable content container
        parent.spawn((
            Node {
                flex_direction: FlexDirection::Column,
                width: Val::Percent(100.),
                ..default()
            },
            CombatLogContent,
        ));
    });
}

/// Logs each attack as it resolves on someone: its damage where it
/// landed, else how it ended.
pub fn on_resolved(
    mut commands: Commands,
    content_query: Query<Entity, With<CombatLogContent>>,
    actors: Query<(&EntityType, Option<&CharacterName>)>,
    assets: Res<AssetServer>,
    viewed: Query<Entity, With<crate::components::Viewed>>,
    mut event_reader: MessageReader<common_bevy::message::Do>,
) {
    use common_bevy::message::{Event as GameEvent, Outcome};

    let Ok(content) = content_query.single() else {
        return;
    };

    // Entries read from the side of the actor the client sees as
    let player_entity = viewed.single().ok();

    for event in event_reader.read() {
        if let GameEvent::Resolved { ent: source, ability, target: Some(ent), damage, outcome, .. } = event.event {
            // A rune letting a foe go is no miss
            let ended = match outcome {
                Outcome::Landed if damage > 0.0 => format!("{damage:.0} dmg"),
                Outcome::Blocked => "blocked".to_string(),
                Outcome::Missed if ability.rune().is_none() => "missed".to_string(),
                Outcome::Interrupted => "interrupted".to_string(),
                Outcome::Landed | Outcome::Missed | Outcome::Cancelled => continue,
            };

            let name = |ent| actors.get(ent).map_or("Unknown", |(typ, name)| called(typ, name));
            let (source_name, target_name) = (name(source), name(ent));

            let timestamp = Local::now().format("%H:%M:%S").to_string();

            let entry_text = format!("[{timestamp}] {source_name} → {target_name}: {ended}");

            // Red where the viewed actor is the source, orange on any other line
            let color = if player_entity == Some(source) { Color::srgb(1.0, 0.3, 0.3) } else { Color::srgb(1.0, 0.6, 0.0) };

            spawn_log_entry(&mut commands, content, assets.load(NAME_FONT), entry_text, color);
        }
    }
}

/// Holds the log to `MAX_ENTRIES`, the oldest going first: the one place
/// it is capped, once a frame, so no entry is taken twice.
pub fn maintain_log(
    mut commands: Commands,
    content_query: Query<&Children, With<CombatLogContent>>,
    entry_query: Query<(), With<CombatLogEntry>>,
) {
    let Ok(children) = content_query.single() else { return };
    let entries: Vec<Entity> = children.iter().filter(|&e| entry_query.contains(e)).collect();
    for &entity in entries.iter().take(entries.len().saturating_sub(MAX_ENTRIES)) {
        commands.entity(entity).despawn();
    }
}

/// Scrolls the log by the wheel while the pointer is over it.
pub fn handle_scroll(
    mut mouse_wheel_events: MessageReader<MouseWheel>,
    mut panel_query: Query<(Entity, &mut ScrollPosition, &ComputedNode), With<CombatLogPanel>>,
    hover_map: Res<HoverMap>,
    parent_query: Query<&ChildOf>,
) {
    let Ok((panel_entity, mut scroll_pos, computed_node)) = panel_query.single_mut() else {
        return;
    };

    // Check if any hovered entity is the panel or a descendant of it
    let hovered_entities = hover_map.get(&PointerId::Mouse);
    let is_over_panel = hovered_entities.is_some_and(|map| {
        map.keys().any(|&entity| entity == panel_entity || parent_query.iter_ancestors(entity).any(|a| a == panel_entity))
    });

    if !is_over_panel {
        return;
    }

    for event in mouse_wheel_events.read() {
        let mut delta = event.y;
        if event.unit == MouseScrollUnit::Line {
            delta *= LINE_HEIGHT;
        }

        scroll_pos.y -= delta;

        let max_scroll = (computed_node.content_size().y - computed_node.size().y)
            * computed_node.inverse_scale_factor();
        scroll_pos.y = scroll_pos.y.clamp(0.0, max_scroll.max(0.0));
    }
}

/// Shows the newest line as one is added.
pub fn auto_scroll_to_bottom(
    entry_query: Query<Entity, Added<CombatLogEntry>>,
    mut panel_query: Query<&mut ScrollPosition, With<CombatLogPanel>>,
) {
    if entry_query.is_empty() {
        return;
    }

    if let Ok(mut scroll_pos) = panel_query.single_mut() {
        scroll_pos.y = f32::MAX;
    }
}

fn spawn_log_entry(
    commands: &mut Commands,
    content: Entity,
    font: Handle<Font>,
    text: String,
    color: Color,
) {
    commands.entity(content).with_children(|parent| {
        parent.spawn((
            Text::new(text),
            TextFont {
                font: font.into(),
                font_size: FontSize::Px(FONT_SIZE),
                ..default()
            },
            TextColor(color),
            CombatLogEntry,
        ));
    });
}

