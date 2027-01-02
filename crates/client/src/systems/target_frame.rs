//! The target frames: what the viewed actor has targeted, a hostile and under
//! it an ally, in the top right corner with nothing behind them. Each shows its
//! target's level, name, triumvirate, health, endurance where it has any, the skill
//! it is activating, in a slot that lights as it comes, and the marks of its
//! status, and stays on the last one targeted while that one stands in the world,
//! so turning away does not blank it.

use bevy::prelude::*;

use common_bevy::{
    components::{activation::Activating, ally_target::AllyTarget, entity_type::*, name::CharacterName, resources::*, target::Target, ActorAttributes},
    message::AbilityType,
};

use crate::{
    plugins::{
        lettering::{heading, number, Inked, CREAM, INK, LESSER, THREAT},
        stone::{framed, Edge, Stone},
    },
    resources::Server,
    systems::{action_bar::icon_path, pools, skill_text, status_marks, ui::MARGIN},
};

/// Which of the viewed actor's targets a frame shows. Every part of a frame
/// carries its lane, and the two differ only in what `Lane` answers.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lane {
    Hostile,
    Ally,
}

pub const LANES: [Lane; 2] = [Lane::Hostile, Lane::Ally];

/// A fixed part of a frame, by what it shows.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Frame,
    Name,
    Triumvirate,
    Health,
    HealthText,
    /// Gone for a target with no endurance
    Endurance,
    Activating,
    /// The slot of the skill it is activating, its room kept with none
    Slot,
    /// How far through that it is, lit from the slot's foot
    Coming,
    Level,
    LevelText,
}

/// The picture of the skill a target is activating, and which it last was.
#[derive(Component, Default)]
pub struct Shown(Option<AbilityType>);

/// How far a frame's top stands from the window's, and the ally's from that: a
/// frame's height and the room between them, in px.
const TOP_PX: f32 = 14.0;
const FRAME_PX: f32 = 138.0;
/// The bars, and how much shorter endurance's is
const BAR_PX: Vec2 = Vec2::new(333.0, 29.0);
const LESS_PX: f32 = 30.0;
const PICTURE_PX: f32 = 72.0;
/// What of a slot is lit as its skill comes
const LIT: Color = Color::srgba(1.0, 0.91, 0.64, 0.3);

impl Lane {
    /// What its target's health is drawn in, and its pin on the compass
    pub fn colour(self) -> Color {
        match self {
            Lane::Hostile => pools::HEALTH,
            Lane::Ally => Color::srgb_u8(0x62, 0xb5, 0x4e),
        }
    }

    /// The target this lane's frame shows: the last the viewed actor held
    pub fn target(self, target: &Target, ally: Option<&AllyTarget>) -> Option<Entity> {
        match self {
            Lane::Hostile => target.last_target,
            Lane::Ally => ally.and_then(|ally| ally.last_target),
        }
    }

    /// The target the viewed actor holds in this lane now, which the bars
    /// over it in the world follow
    pub fn held(self, target: &Target, ally: Option<&AllyTarget>) -> Option<Entity> {
        match self {
            Lane::Hostile => target.entity,
            Lane::Ally => ally.and_then(|ally| ally.entity),
        }
    }
}

/// The colour of the hexagon a target's level stands on, `diff` levels above the
/// viewed actor's: dark more than five below, green two to five below, stone
/// within one, red above that.
fn level_color(diff: i32) -> Color {
    if diff < -5 {
        Color::srgb_u8(0x8f, 0x87, 0x76)
    } else if diff <= -2 {
        Color::srgb_u8(0x8c, 0xc7, 0x7c)
    } else if diff <= 1 {
        Color::srgb_u8(0xc4, 0xbc, 0xab)
    } else {
        THREAT
    }
}

/// The share of a pool `max` deep that `state` fills
fn share(state: f32, max: f32) -> f32 {
    if max > 0.0 { (state / max).clamp(0.0, 1.0) } else { 0.0 }
}

/// What the actor `typ` is called: by its own name where it has one, else
/// by what it is.
pub fn called<'a>(typ: &EntityType, name: Option<&'a CharacterName>) -> &'a str {
    name.map_or(typ.display_name(), CharacterName::as_str)
}

/// Builds both frames, hidden until their lane has a target.
pub fn setup(
    mut commands: Commands,
    query: Query<Entity, With<IsDefaultUiCamera>>,
) {
    let camera = query.single().expect("query did not return exactly one result");

    for lane in LANES {
        let words = |part: Part, font: TextFont, colour: Color| (lane, part, Text::default(), font, TextColor(colour), TextLayout::no_wrap(), Inked);
        commands.spawn((
            UiTargetCamera(camera),
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(TOP_PX + lane as usize as f32 * FRAME_PX),
                right: Val::Px(MARGIN),
                column_gap: Val::Px(12.),
                align_items: AlignItems::FlexStart,
                ..default()
            },
            Visibility::Hidden,
            (lane, Part::Frame),
        ))
        .with_children(|frame| {
            // Left of the rest, which then stays where it is whether there is a skill or none
            let (whole, inset) = framed(PICTURE_PX);
            let within = || Node { position_type: PositionType::Absolute, left: Val::Px(inset), width: Val::Px(PICTURE_PX), ..default() };
            frame.spawn((lane, Part::Slot, Visibility::Hidden, Node { width: Val::Px(whole), height: Val::Px(whole), flex_shrink: 0., ..default() })).with_children(|slot| {
                slot.spawn((lane, Shown::default(), ImageNode::default(), Node { top: Val::Px(inset), height: Val::Px(PICTURE_PX), ..within() }));
                slot.spawn((lane, Part::Coming, BackgroundColor(LIT), Node { bottom: Val::Px(inset), height: Val::Px(0.), ..within() }));
                slot.spawn((Stone::Frame(Edge::Plain), Node { position_type: PositionType::Absolute, width: Val::Percent(100.), height: Val::Percent(100.), ..default() }));
            });
            frame.spawn(Node { flex_direction: FlexDirection::Column, align_items: AlignItems::FlexEnd, row_gap: Val::Px(5.), ..default() }).with_children(|told| {
                told.spawn(Node { align_items: AlignItems::Center, column_gap: Val::Px(10.), height: Val::Px(32.), ..default() }).with_children(|line| {
                    line.spawn(words(Part::Triumvirate, TextFont { font_size: FontSize::Px(17.), ..default() }, LESSER));
                    line.spawn(words(Part::Name, heading(30.), CREAM));
                    line.spawn((lane, Part::Level, Stone::Hexagon(level_color(0)), Node { width: Val::Px(35.), height: Val::Px(31.), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() }))
                        .with_child((lane, Part::LevelText, Text::default(), number(19.), TextColor(INK)));
                });
                told.spawn((
                    lane,
                    Part::Health,
                    Stone::Bar { colour: lane.colour(), share: 0.0 },
                    Node { width: Val::Px(BAR_PX.x), height: Val::Px(BAR_PX.y), justify_content: JustifyContent::FlexEnd, align_items: AlignItems::Center, padding: UiRect::right(Val::Px(14.)), ..default() },
                ))
                .with_child(words(Part::HealthText, number(18.), Color::WHITE));
                // In the colour the viewed actor's own has
                told.spawn((lane, Part::Endurance, Stone::Rail { colour: pools::ENDURANCE, share: 0.0 }, Node { width: Val::Px(BAR_PX.x - LESS_PX), height: Val::Px(11.), ..default() }));
                // Its room is kept with none, so the frame holds its height
                told.spawn((words(Part::Activating, number(19.), THREAT), Node { min_height: Val::Px(23.), ..default() }));
                // Its stance, block and holds
                status_marks::row(told, status_marks::Of::Last(lane), Node { justify_content: JustifyContent::FlexEnd, ..default() });
            });
        });
    }
}

/// Shows in each frame the lane's last target while it stands in the
/// world, and hides the frame with none, or while the viewed actor is dead.
/// A target with no health, a settler, shows its name over an empty bar
/// and no level.
#[allow(clippy::type_complexity)]
pub fn update(
    mut parts: Query<(&Lane, &Part, &mut Visibility, Option<&mut Text>, Option<&mut Node>, Option<&mut Stone>)>,
    mut pictures: Query<(&Lane, &mut Shown, &mut ImageNode)>,
    viewed: Query<(&Health, &Target, Option<&AllyTarget>, Option<&ActorAttributes>), With<crate::components::Viewed>>,
    targets: Query<(&EntityType, Option<&CharacterName>, Option<&Health>, Option<&Endurance>, Option<&ActorAttributes>, Option<&Activating>)>,
    assets: Res<AssetServer>,
    server: Res<Server>,
    time: Res<Time>,
) {
    let Ok((own_health, target, ally, own_attrs)) = viewed.single() else {
        return;
    };
    let shown = LANES.map(|lane| {
        lane.target(target, ally)
            .filter(|_| own_health.state > 0.0)
            .and_then(|ent| targets.get(ent).ok())
    });

    // A part that shows what it did is not written: its text would be shaped
    // again, and the frame laid out.
    let say = |text: Option<Mut<Text>>, now: &str| {
        if let Some(mut text) = text.filter(|text| text.0 != now) {
            text.0 = now.to_string();
        }
    };
    let cut = |stone: Option<Mut<Stone>>, now: Stone| {
        if let Some(mut stone) = stone {
            stone.set_if_neq(now);
        }
    };
    for (lane, part, mut visibility, text, node, stone) in &mut parts {
        let Some((typ, name, health, endurance, attrs, activating)) = shown[*lane as usize] else {
            // A frame hides its parts with it
            if *part == Part::Frame {
                visibility.set_if_neq(Visibility::Hidden);
            }
            continue;
        };
        let level = attrs.map(|attrs| attrs.total_level() as i32);
        let activation = activating.and_then(|activating| activating.0);
        match part {
            Part::Frame => {
                visibility.set_if_neq(Visibility::Visible);
            }
            Part::Name => say(text, called(typ, name)),
            Part::Triumvirate => {
                if let EntityType::Actor(actor) = typ {
                    say(text, &format!("{} / {}", actor.approach.display_name(), actor.resilience.display_name()));
                }
            }
            Part::Health => cut(stone, Stone::Bar { colour: lane.colour(), share: health.map_or(0.0, |health| share(health.state, health.max)) }),
            Part::HealthText => say(text, &health.map_or(String::new(), |health| format!("{:.0}", health.state))),
            Part::Endurance => {
                visibility.set_if_neq(if endurance.is_some() { Visibility::Inherited } else { Visibility::Hidden });
                cut(stone, Stone::Rail { colour: pools::ENDURANCE, share: endurance.map_or(0.0, |endurance| share(endurance.state, endurance.max)) });
            }
            Part::Activating => say(text, &activation.map_or(String::new(), |activation| skill_text::name(activation.ability))),
            // A blow has no picture: no bar holds one
            Part::Slot => {
                let pictured = activation.is_some_and(|activation| activation.ability.pooled());
                visibility.set_if_neq(if pictured { Visibility::Inherited } else { Visibility::Hidden });
            }
            Part::Coming => {
                let height = Val::Px(PICTURE_PX * activation.map_or(0.0, |activation| activation.progress(server.now(time.elapsed().as_millis()))));
                if let Some(mut node) = node.filter(|node| node.height != height) {
                    node.height = height;
                }
            }
            // The level its attributes give it, coloured by the gap to the viewed actor's own
            Part::Level => {
                visibility.set_if_neq(if level.is_some() { Visibility::Inherited } else { Visibility::Hidden });
                let diff = level.map_or(0, |level| level - own_attrs.map_or(level, |own| own.total_level() as i32));
                cut(stone, Stone::Hexagon(level_color(diff)));
            }
            Part::LevelText => say(text, &level.map_or(String::new(), |level| level.to_string())),
        }
    }
    for (lane, mut was, mut picture) in &mut pictures {
        let now = shown[*lane as usize].and_then(|(.., activating)| activating?.0).map(|activation| activation.ability).filter(|ability| ability.pooled());
        if let Some(ability) = now.filter(|_| was.0 != now) {
            was.0 = now;
            picture.image = assets.load(icon_path(ability));
        }
    }
}
