use bevy::prelude::*;

use common_bevy::{
    commitment::Commitment,
    components::{Actor, ActorAttributes, Attribute, Pair},
    gear,
};

use crate::systems::{
    bag_panel,
    equipment_panel::{self, CURSOR_ROW, OTHER_ROW},
};
use common_bevy::tuning::Tuning;

/// The panel's tabs, stacked down its left edge in this order.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum PanelTab {
    #[default]
    Attributes,
    Skills,
    Equipment,
    Mounts,
    Bag,
}

impl PanelTab {
    pub const ALL: [PanelTab; 5] = [PanelTab::Attributes, PanelTab::Skills, PanelTab::Equipment, PanelTab::Mounts, PanelTab::Bag];

    pub fn name(self) -> &'static str {
        match self {
            PanelTab::Attributes => "Attributes",
            PanelTab::Skills => "Skills",
            PanelTab::Equipment => "Equipment",
            PanelTab::Mounts => "Mounts",
            PanelTab::Bag => "Bag",
        }
    }

    pub fn above(self) -> PanelTab {
        let at = Self::ALL.iter().position(|&tab| tab == self).unwrap_or(0);
        Self::ALL[at.saturating_sub(1)]
    }

    pub fn below(self) -> PanelTab {
        let at = Self::ALL.iter().position(|&tab| tab == self).unwrap_or(0);
        Self::ALL[(at + 1).min(Self::ALL.len() - 1)]
    }
}

/// A tab's content, shown while its tab is chosen.
#[derive(Component)]
pub struct TabContent(pub PanelTab);

/// A tab's label in the strip.
#[derive(Component)]
pub struct TabLabel(pub PanelTab);

/// Marker component for the character panel root node
#[derive(Component)]
pub struct CharacterPanel;

/// One of the three axes, as the tab draws it: its left attribute, the
/// one a negative axis commits to, and its right
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Axis {
    VitalityKnowledge,
    PowerTechnique,
    TalentResolve,
}

impl Axis {
    /// Its attributes, left then right
    pub fn ends(self) -> (Attribute, Attribute) {
        match self {
            Axis::VitalityKnowledge => (Attribute::Vitality, Attribute::Knowledge),
            Axis::PowerTechnique => (Attribute::Power, Attribute::Technique),
            Axis::TalentResolve => (Attribute::Talent, Attribute::Resolve),
        }
    }

    /// Its place among a respec's pairs
    pub fn place(self) -> usize {
        self as usize
    }
}

/// Marker component for attribute title row (contains reach values)
#[derive(Component)]
pub struct AttributeTitle(pub Axis);

/// Marker for left current value text
#[derive(Component)]
pub struct LeftCurrentValue(pub Axis);

/// Marker for right current value text
#[derive(Component)]
pub struct RightCurrentValue(pub Axis);

/// Marker component for the visual attribute bar
#[derive(Component, Debug)]
pub struct AttributeBar(pub Axis);

/// Marker for the spectrum range indicator within the bar
#[derive(Component)]
pub struct SpectrumRange;

/// Marker for the axis position indicator (yellow bar)
#[derive(Component)]
pub struct AxisMarker;

/// One of the three ways an attribute is read
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Reading {
    /// From its reach, the same wherever the shift sits
    Absolute,
    /// From its share as it is shifted now, against a foe's
    Contest,
    /// From that share in tiers
    Commitment,
}

impl Reading {
    pub const ALL: [Reading; 3] = [Reading::Absolute, Reading::Contest, Reading::Commitment];
}

/// A stat: one reading of one attribute
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Stat {
    pub attribute: Attribute,
    pub reading: Reading,
}

impl Stat {
    pub fn name(self) -> &'static str {
        match self.reading {
            Reading::Absolute => self.attribute.absolute(),
            Reading::Contest => self.attribute.contest(),
            Reading::Commitment => Commitment::of(self.attribute).name(),
        }
    }
}

/// A stat's cell beside its pair's sliders, which says what the stat gives
/// while the pointer rests on it (`help::Describes`)
#[derive(Component)]
pub struct StatCell(pub Stat);

/// The value shown in a stat's cell
#[derive(Component)]
pub struct StatValue(pub Stat);

/// A stat only what is worn gives, in its cell under the pairs
#[derive(Component)]
pub struct WornValue(pub gear::Stat);

/// The stats no build gives
const WORN: [gear::Stat; 3] = [gear::Stat::Haste, gear::Stat::Precision, gear::Stat::Recovery];

/// A pair's section of the attributes tab, by the pair's place in a respec.
#[derive(Component)]
pub struct PairSection(pub usize);

/// Marker for the label that applies the respec
#[derive(Component)]
pub struct ApplyRespecLabel;

/// Marker for the apply label's text (shows budget)
#[derive(Component)]
pub struct ApplyLabelText;

/// Resource to track character panel visibility and the respec in hand
#[derive(Resource, Default)]
pub struct CharacterPanelState {
    pub visible: bool,
    pub tab: PanelTab,
    /// The bag row the digits act on.
    pub bag_row: usize,
    /// The pair of the attributes tab the digits act on.
    pub pair: usize,
    /// The respec being drafted: present exactly while it differs from the
    /// pairs the character has.
    pub pending_respec: Option<[Pair; 3]>,
    /// The row of skills of the skills tab the digits act on.
    pub skill_row: usize,
    /// The skill picked in the skills tab, to go on the bar key pressed next.
    pub picked: Option<common_bevy::message::AbilityType>,
}

impl CharacterPanelState {
    pub fn has_pending_changes(&self) -> bool {
        self.pending_respec.is_some()
    }

    /// Shows `tab`, letting go of the skill picked in the one before.
    pub fn show(&mut self, tab: PanelTab) {
        self.tab = tab;
        self.picked = None;
    }

    /// The skill the bar's keys place rather than use: one picked while the
    /// skills tab shows.
    pub fn placing(&self) -> Option<common_bevy::message::AbilityType> {
        self.picked.filter(|_| self.visible && self.tab == PanelTab::Skills)
    }
}

pub const KEYCODE_CHARACTER_PANEL: KeyCode = KeyCode::KeyI;

/// A pair's stats beside its sliders: a column to each attribute, its
/// three readings down it
macro_rules! create_stat_section {
    ($parent:expr, $left:expr, $left_color:expr, $right:expr, $right_color:expr) => {
        $parent.spawn((
            Node {
                flex_direction: FlexDirection::Row,
                align_items: AlignItems::Center,
                column_gap: Val::Px(12.),
                width: Val::Px(375.),
                padding: UiRect::all(Val::Px(10.)),
                border_radius: BorderRadius::all(Val::Px(4.)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.15, 0.15, 0.15, 0.8)),
        ))
        .with_children(|section| {
            for (attribute, color) in [($left, $left_color), ($right, $right_color)] {
                section
                    .spawn(Node { flex_direction: FlexDirection::Column, flex_grow: 1.0, flex_basis: Val::Px(0.), ..default() })
                    .with_children(|column| {
                        for reading in Reading::ALL {
                            create_stat_cell!(column, Stat { attribute, reading }, color);
                        }
                    });
            }
        });
    };
}

macro_rules! create_stat_cell {
    ($parent:expr, $stat:expr, $color:expr) => {
        $parent.spawn((
            StatCell($stat),
            crate::systems::help::Describes::default(),
            Node {
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::SpaceBetween,
                padding: UiRect::axes(Val::Px(4.), Val::Px(2.)),
                ..default()
            },
        ))
        .with_children(|cell| {
            // The cell takes the pointer, not its text
            cell.spawn((
                Text::new($stat.name()),
                TextFont { font_size: FontSize::Px(12.0), ..default() },
                TextColor($color),
                Pickable::IGNORE,
            ));
            cell.spawn((
                StatValue($stat),
                Text::new("0"),
                TextFont { font_size: FontSize::Px(12.0), ..default() },
                TextColor(Color::srgb(0.85, 0.85, 0.85)),
                Pickable::IGNORE,
            ));
        });
    };
}

macro_rules! create_attribute_section {
    ($parent:expr, $axis:expr, $left_color:expr, $right_color:expr) => {
        $parent
        .spawn((
            PairSection($axis.place()),
            Node {
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                flex_grow: 1.0,
                row_gap: Val::Px(5.),
                padding: UiRect::all(Val::Px(10.)),
                border_radius: BorderRadius::all(Val::Px(4.)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.15, 0.15, 0.15, 0.8)),
        ))
        .with_children(|section| {
            // Title row: reach LABEL ↔ LABEL reach
            section.spawn((
                AttributeTitle($axis),
                Node {
                    flex_direction: FlexDirection::Row,
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    margin: UiRect::bottom(Val::Px(2.)),
                    ..default()
                },
            )).with_children(|title_row| {
                // Left reach value (outer)
                title_row.spawn((
                    Text::new("0"),
                    TextFont { font_size: FontSize::Px(12.0), ..default() },
                    TextColor(Color::srgb(0.6, 0.6, 0.6)),
                ));
                // Left attribute name
                title_row.spawn((
                    Text::new($axis.ends().0.name().to_uppercase()),
                    TextFont { font_size: FontSize::Px(14.0), ..default() },
                    TextColor($left_color),
                ));
                // Right attribute name
                title_row.spawn((
                    Text::new($axis.ends().1.name().to_uppercase()),
                    TextFont { font_size: FontSize::Px(14.0), ..default() },
                    TextColor($right_color),
                ));
                // Right reach value (outer)
                title_row.spawn((
                    Text::new("0"),
                    TextFont { font_size: FontSize::Px(12.0), ..default() },
                    TextColor(Color::srgb(0.6, 0.6, 0.6)),
                ));
            });

            // Bar and current values row
            section.spawn((
                Node {
                    flex_direction: FlexDirection::Row,
                    justify_content: JustifyContent::SpaceBetween,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(8.),
                    ..default()
                },
            )).with_children(|bar_row| {
                // Left value container
                bar_row.spawn((
                    Node {
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(4.),
                        min_width: Val::Px(80.),  // Reserve space for the value
                        ..default()
                    },
                ))
                .with_children(|left_container| {
                    left_container.spawn((
                        LeftCurrentValue($axis),
                        Text::new("0"),
                        Node {
                            flex_grow: 1.,
                            ..default()
                        },
                        TextFont { font_size: FontSize::Px(13.0), ..default() },
                        TextColor(Color::srgb(0.9, 0.9, 0.9)),
                        TextLayout::justify(Justify::Center),
                    ));
                });

                // Visual bar container
                bar_row.spawn((
                    Node {
                        position_type: PositionType::Relative,
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        ..default()
                    },
                ))
                .with_children(|bar_wrapper| {
                    // The actual bar
                    bar_wrapper.spawn((
                        AttributeBar($axis),
                        Node {
                            width: Val::Px(235.),
                            height: Val::Px(20.),
                            position_type: PositionType::Relative,
                            ..default()
                        },
                    )).with_children(|bar_container| {
                        // The track, the ceiling out to either side (`ActorAttributes::ceiling`)
                        bar_container.spawn((
                            Node {
                                width: Val::Percent(100.),
                                height: Val::Percent(100.),
                                position_type: PositionType::Absolute,
                                border_radius: BorderRadius::all(Val::Px(4.)),
                                ..default()
                            },
                            BackgroundColor(Color::srgba(0.2, 0.2, 0.2, 1.0)),
                        ));

                        // Center line (at 0)
                        bar_container.spawn((
                            Node {
                                width: Val::Px(2.),
                                height: Val::Percent(100.),
                                position_type: PositionType::Absolute,
                                left: Val::Percent(50.),
                                ..default()
                            },
                            BackgroundColor(Color::srgba(0.5, 0.5, 0.5, 0.8)),
                        ));

                        // Its spans are laid by `update_attributes`
                        bar_container.spawn((
                            SpectrumRange,
                            Node {
                                height: Val::Percent(100.),
                                position_type: PositionType::Absolute,
                                left: Val::Percent(50.),
                                width: Val::Px(0.),
                                border_radius: BorderRadius::all(Val::Px(3.)),
                                ..default()
                            },
                            BackgroundColor(Color::srgba(0.3, 0.5, 0.7, 0.4)),
                        ));

                        // Axis bar - shows current available range
                        bar_container.spawn((
                            AxisMarker,
                            Node {
                                width: Val::Px(0.),
                                height: Val::Percent(100.),
                                position_type: PositionType::Absolute,
                                left: Val::Percent(50.),
                                border_radius: BorderRadius::all(Val::Px(2.)),
                                ..default()
                            },
                            BackgroundColor(Color::srgba(1.0, 0.8, 0.0, 0.6)),
                        ));
                    });
                });

                // Right value container
                bar_row.spawn((
                    Node {
                        flex_direction: FlexDirection::Row,
                        align_items: AlignItems::Center,
                        column_gap: Val::Px(4.),
                        min_width: Val::Px(80.),  // Reserve space to match left side
                        justify_content: JustifyContent::FlexEnd,
                        ..default()
                    },
                ))
                .with_children(|right_container| {
                    right_container.spawn((
                        RightCurrentValue($axis),
                        Text::new("0"),
                        Node {
                            flex_grow: 1.,
                            ..default()
                        },
                        TextFont { font_size: FontSize::Px(13.0), ..default() },
                        TextColor(Color::srgb(0.9, 0.9, 0.9)),
                        TextLayout::justify(Justify::Center),
                    ));
                });
            });
        });
    };
}

pub fn setup(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
) {
    // The panel: a bordered frame round a strip of tabs and the chosen tab's
    // content, which the open tab joins in the content's own colour.
    let panel = commands
        .spawn((
            CharacterPanel,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(20.),
                top: Val::Px(100.),
                // Laid from the right, so the tabs, spawned first, stand to the right of the content
                flex_direction: FlexDirection::RowReverse,
                padding: UiRect::all(Val::Px(12.)),
                border: UiRect::all(Val::Px(1.)),
                border_radius: BorderRadius::all(Val::Px(8.)),
                ..default()
            },
            BackgroundColor(FRAME),
            BorderColor::all(PANE_EDGE),
            Visibility::Hidden,
            // Over the text box, which a panel of many wearables reaches down to
            ZIndex(1),
        ))
        .id();
    spawn_tab_strip(&mut commands, panel);
    let content = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                width: Val::Px(PANE_WIDTH),
                flex_shrink: 0.0,
                padding: UiRect::new(Val::Px(20.), Val::Px(20.), Val::Px(20.), Val::Px(10.)),
                border_radius: BorderRadius::all(Val::Px(8.)),
                ..default()
            },
            BackgroundColor(PANE),
            ChildOf(panel),
        ))
        .id();
    let attributes = commands
        .spawn((
            TabContent(PanelTab::Attributes),
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(15.),
                ..default()
            },
            ChildOf(content),
        ))
        .id();
    crate::systems::skills_panel::spawn_tab(&mut commands, content, &asset_server);
    equipment_panel::spawn_tab(&mut commands, content);
    crate::systems::mounts_panel::spawn_tab(&mut commands, content);
    bag_panel::spawn_tab(&mut commands, content);

    commands
        .entity(attributes)
        .with_children(|parent| {
            // One row to a pair: its sliders, and each of its two
            // attributes read three ways, a cell saying what its stat
            // gives while the pointer rests on it.
            parent.spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    row_gap: Val::Px(15.),
                    ..default()
                },
            ))
            .with_children(|main| {
                let colors = [
                    (Axis::VitalityKnowledge, Color::srgb(0.9, 0.5, 0.5), Color::srgb(0.9, 0.9, 0.5)),
                    (Axis::PowerTechnique, Color::srgb(0.5, 0.8, 0.5), Color::srgb(0.5, 0.7, 0.9)),
                    (Axis::TalentResolve, Color::srgb(0.7, 0.5, 0.9), Color::srgb(0.9, 0.6, 0.3)),
                ];
                for (axis, left_color, right_color) in colors {
                    let (left, right) = axis.ends();
                    main.spawn(Node { flex_direction: FlexDirection::Row, column_gap: Val::Px(20.), ..default() }).with_children(|pair| {
                        create_attribute_section!(pair, axis, left_color, right_color);
                        create_stat_section!(pair, left, left_color, right, right_color);
                    });
                }
                main.spawn((
                    Node { flex_direction: FlexDirection::Row, column_gap: Val::Px(20.), padding: UiRect::all(Val::Px(10.)), border_radius: BorderRadius::all(Val::Px(4.)), ..default() },
                    BackgroundColor(OTHER_ROW),
                ))
                .with_children(|row| {
                    for stat in WORN {
                        row.spawn((
                            crate::systems::help::Describes(describe_worn(stat).to_string()),
                            Node { flex_direction: FlexDirection::Row, justify_content: JustifyContent::SpaceBetween, flex_grow: 1.0, flex_basis: Val::Px(0.), padding: UiRect::axes(Val::Px(4.), Val::Px(2.)), ..default() },
                        ))
                        .with_children(|cell| {
                            let font = TextFont { font_size: FontSize::Px(12.0), ..default() };
                            cell.spawn((Text::new(stat.name()), font.clone(), TextColor(Color::srgb(0.75, 0.75, 0.75)), Pickable::IGNORE));
                            cell.spawn((WornValue(stat), Text::new(""), font, TextColor(Color::srgb(0.85, 0.85, 0.85)), Pickable::IGNORE));
                        });
                    }
                });
            });

            use crate::systems::keycap::{hint_row, keycap, Hint};
            // The keys are laid out as a pair is drawn: spectrum over its
            // bar, axis at its ends, shift along it.
            hint_row(parent, None, &[
                Hint::either(&crate::caps!([KeyCode::Numpad7, KeyCode::Numpad9]), "spectrum -/+"),
                Hint::either(&crate::caps!([KeyCode::Numpad4, KeyCode::Numpad6]), "axis left/right"),
                Hint::either(&crate::caps!([KeyCode::Numpad1, KeyCode::Numpad3]), "shift left/right"),
            ]);
            parent
                .spawn(Node { flex_direction: FlexDirection::Row, align_items: AlignItems::Center, column_gap: Val::Px(12.), ..default() })
                .with_children(|row| {
                    hint_row(row, None, &[Hint::key(crate::cap!(KeyCode::NumpadDecimal), "next pair")]);
                    // Hidden until a respec is in hand.
                    row.spawn((
                        ApplyRespecLabel,
                        Node {
                            height: Val::Px(30.),
                            padding: UiRect::horizontal(Val::Px(10.)),
                            column_gap: Val::Px(8.),
                            align_items: AlignItems::Center,
                            ..default()
                        },
                        BackgroundColor(Color::srgb(0.3, 0.7, 0.3)),
                        Visibility::Hidden,
                    ))
                    .with_children(|label| {
                        keycap(label, crate::cap!(KeyCode::NumpadEnter));
                        label.spawn((
                            ApplyLabelText,
                            Text::new("apply"),
                            TextFont { font_size: FontSize::Px(14.0), ..default() },
                        ));
                    });
                });
        });
}

/// Opens and shuts the panel on its key.
pub fn toggle_panel(
    mut keys: crate::systems::help::Keys,
    mut state: ResMut<CharacterPanelState>,
    mut query: Query<&mut Visibility, With<CharacterPanel>>,
) {
    if keys.world().pressed(KEYCODE_CHARACTER_PANEL, "Open or close the character panel") {
        if let Ok(mut visibility) = query.single_mut() {
            if state.visible {
                close(&mut state, &mut visibility);
            } else {
                state.visible = true;
                *visibility = Visibility::Visible;
            }
        }
    }
}

/// Closes the panel as the character it is of is gone.
pub fn part(_: On<crate::plugins::shell::Parted>, mut state: ResMut<CharacterPanelState>, mut view: Query<&mut Visibility, With<CharacterPanel>>) {
    if let Ok(mut visibility) = view.single_mut() {
        close(&mut state, &mut visibility);
    }
}

/// Closes the panel, dropping any respec not yet applied and the skill
/// picked.
pub fn close(state: &mut CharacterPanelState, visibility: &mut Visibility) {
    state.visible = false;
    state.pending_respec = None;
    state.picked = None;
    *visibility = Visibility::Hidden;
}

const PANE_WIDTH: f32 = 860.0;
pub(crate) const PANE: Color = Color::srgba(0.1, 0.1, 0.1, 0.9);
pub(crate) const PANE_EDGE: Color = Color::srgb(0.4, 0.4, 0.4);
/// The frame round the strip and the content.
const FRAME: Color = Color::srgba(0.04, 0.04, 0.04, 0.95);
/// A shut tab: a shade of its own, so the open one, in the pane's colour,
/// is told from it at a glance.
pub(crate) const SHUT: Color = Color::srgba(0.22, 0.22, 0.22, 0.9);

/// A tab's frame in the strip, with no line round it: a shut tab is a
/// shade of its own, and the open one the content's colour, so nothing
/// parts the two.
#[derive(Component)]
pub struct TabFrame(pub PanelTab);

fn spawn_tab_strip(commands: &mut Commands, panel: Entity) {
    commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.),
                width: Val::Px(120.),
                padding: UiRect::vertical(Val::Px(12.)),
                ..default()
            },
            ChildOf(panel),
        ))
        .with_children(|strip| {
            // The key to the tab above stands over the tabs, and the key to the one below under them
            crate::systems::keycap::keycap_at(strip, crate::cap!(KeyCode::NumpadSubtract), Node { margin: UiRect::left(Val::Px(8.)), ..default() });
            for tab in PanelTab::ALL {
                strip
                    .spawn((
                        TabFrame(tab),
                        Node {
                            justify_content: JustifyContent::FlexStart,
                            padding: UiRect::axes(Val::Px(12.), Val::Px(8.)),
                            border_radius: BorderRadius::right(Val::Px(6.)),
                            ..default()
                        },
                        BackgroundColor(SHUT),
                    ))
                    .with_children(|frame| {
                        frame.spawn((
                            TabLabel(tab),
                            Text::new(tab.name()),
                            TextFont { font_size: FontSize::Px(14.0), ..default() },
                            TextColor(Color::srgb(0.6, 0.6, 0.6)),
                        ));
                    });
            }
            crate::systems::keycap::keycap_at(strip, crate::cap!(KeyCode::NumpadAdd), Node { margin: UiRect::left(Val::Px(8.)), ..default() });
            use crate::systems::keycap::{hint_column, Hint};
            hint_column(strip, &[Hint::key(crate::cap!(KEYCODE_CHARACTER_PANEL), "close")], Node { margin: UiRect::new(Val::Px(8.), Val::Px(0.), Val::Px(8.), Val::Px(0.)), align_self: AlignSelf::FlexStart, ..default() });
        });
}

/// Shows the chosen tab's content, opens its frame into the pane and
/// marks its label.
pub fn update_tabs(
    state: Res<CharacterPanelState>,
    mut contents: Query<(&TabContent, &mut Node)>,
    mut frames: Query<(&TabFrame, &mut BackgroundColor)>,
    mut labels: Query<(&TabLabel, &mut TextColor)>,
) {
    if !state.is_changed() {
        return;
    }
    for (content, mut node) in &mut contents {
        node.display = if content.0 == state.tab { Display::Flex } else { Display::None };
    }
    for (frame, mut background) in &mut frames {
        // The open frame is the content's colour, and a shut one a shade of its own
        *background = BackgroundColor(if frame.0 == state.tab { PANE } else { SHUT });
    }
    for (label, mut color) in &mut labels {
        let open = label.0 == state.tab;
        *color = TextColor(if open { Color::srgb(0.95, 0.85, 0.5) } else { Color::srgb(0.6, 0.6, 0.6) });
    }
}

/// Update attribute text and bar visuals when panel is visible
pub fn update_attributes(
    tuning: Res<Tuning>,
    state: Res<CharacterPanelState>,
    player_query: Query<&ActorAttributes, With<Actor>>,
    title_query: Query<(Entity, &AttributeTitle)>,
    left_value_query: Query<(Entity, &LeftCurrentValue)>,
    right_value_query: Query<(Entity, &RightCurrentValue)>,
    bar_query: Query<(Entity, &AttributeBar)>,
    mut cells: Query<(&StatCell, &mut crate::systems::help::Describes)>,
    values: Query<(Entity, &StatValue)>,
    worn: Query<(Entity, &WornValue)>,
    mut spectrum_query: Query<&mut Node, (With<SpectrumRange>, Without<AxisMarker>)>,
    mut axis_query: Query<&mut Node, (With<AxisMarker>, Without<SpectrumRange>)>,
    mut text_query: Query<&mut Text>,
    children: Query<&Children>,
) {
    if !state.visible {
        return;
    }

    let Ok(attrs) = player_query.single() else {
        return;
    };

    // Use draft values if available, otherwise use committed values
    let draft_attrs = if let Some(draft) = &state.pending_respec {
        // Create a temporary ActorAttributes with draft values for display
        let mut temp_attrs = attrs.clone();
        temp_attrs.apply_respec(*draft);
        Some(temp_attrs)
    } else {
        None
    };
    let display_attrs = draft_attrs.as_ref().unwrap_or(attrs);

    // The bar spans the actual character's ceiling, not the draft's, so its
    // scale holds still while a draft is laid out
    let max_attr_scaled = attrs.ceiling() as i16;

    // A text that says what it did is not written: it would be shaped again,
    // and the panel laid out.
    let mut say = |entity: Entity, now: String| {
        if let Ok(mut text) = text_query.get_mut(entity) {
            if text.0 != now {
                text.0 = now;
            }
        }
    };
    // A title's reaches are its first child and its last
    for (title_entity, title) in &title_query {
        let (left, right) = title.0.ends();
        if let Ok(&[left_reach, _, _, right_reach, ..]) = children.get(title_entity).map(|children| &**children) {
            say(left_reach, display_attrs.reach(left).to_string());
            say(right_reach, display_attrs.reach(right).to_string());
        }
    }
    for (entity, value) in &left_value_query {
        say(entity, display_attrs.value(value.0.ends().0).to_string());
    }
    for (entity, value) in &right_value_query {
        say(entity, display_attrs.value(value.0.ends().1).to_string());
    }

    for (bar_entity, bar) in &bar_query {
        let (left, right) = bar.0.ends();
        let (left_reach, right_reach) = (display_attrs.reach(left), display_attrs.reach(right));
        let (left_current, right_current) = (display_attrs.value(left), display_attrs.value(right));

        if let Ok(bar_children) = children.get(bar_entity) {
            for child in bar_children.iter() {
                // Update spectrum range (blue bar - shows reach values)
                if let Ok(mut node) = spectrum_query.get_mut(child) {
                    place_span(&mut node, left_reach, right_reach, max_attr_scaled);
                }
                // Update axis bar (yellow bar - shows current available values)
                if let Ok(mut node) = axis_query.get_mut(child) {
                    place_span(&mut node, left_current, right_current, max_attr_scaled);
                }
            }
        }
    }

    for (cell, mut describes) in &mut cells {
        let now = describe(cell.0);
        if describes.0 != now {
            describes.0 = now.to_string();
        }
    }
    for (entity, value) in &values {
        say(entity, shown(display_attrs, value.0, &tuning));
    }
    for (entity, value) in &worn {
        say(entity, format!("+{:.0}%", display_attrs.gear().adds(&tuning, value.0) * 100.0));
    }
}

/// What a stat only worn gives, said to the one who holds it
fn describe_worn(stat: gear::Stat) -> &'static str {
    match stat {
        gear::Stat::Haste => "Your swings and skills are over sooner, and the rest behind a swing with them.",
        gear::Stat::Precision => "How often a hit of yours is critical, and lands far harder.",
        _ => "Your pool refills faster.",
    }
}

/// What `stat` shows in its cell for an actor with `attrs`. An absolute
/// is what the fight reads: health, the load a bar holds, how much harder
/// hits land, how much longer their effects last, the pool, the share of
/// damage spared at a full pool. A contest is the attribute's share of the
/// whole build, and what is worn for it. A commitment is its tier of the ladder's eight, then how
/// much of the core, the facet and the capstone is held.
fn shown(attrs: &ActorAttributes, stat: Stat, tuning: &Tuning) -> String {
    let percent = |share: f32| format!("{:.0}%", share * 100.0);
    match (stat.reading, stat.attribute) {
        (Reading::Absolute, Attribute::Vitality) => format!("{:.0}", attrs.constitution(tuning)),
        (Reading::Absolute, Attribute::Knowledge) => format!("{:.0}", attrs.repertoire(tuning)),
        (Reading::Absolute, Attribute::Power) => format!("+{}", percent(attrs.force(tuning) - 1.0)),
        (Reading::Absolute, Attribute::Technique) => format!("+{}", percent(attrs.grasp(tuning) - 1.0)),
        (Reading::Absolute, Attribute::Talent) => format!("{:.0}", attrs.reserve(tuning)),
        (Reading::Absolute, Attribute::Resolve) => percent(attrs.composure(tuning, 1.0)),
        (Reading::Contest, attribute) => percent(attrs.contest(tuning, attribute)),
        (Reading::Commitment, attribute) => {
            let rungs = attrs.rungs(Commitment::of(attribute));
            format!("{} {} {}  {}/{}", rungs.core, rungs.facet, rungs.capstone, attrs.tier(attribute), common_bevy::commitment::MARKS.len())
        }
    }
}

/// What `stat` gives, said to the one who holds it
fn describe(stat: Stat) -> &'static str {
    match (stat.reading, stat.attribute) {
        (Reading::Absolute, Attribute::Vitality) => "How much damage you can take before you fall.",
        (Reading::Contest, Attribute::Vitality) => "Hits on you roll toward the low end of their damage, against your attacker's Practice.",
        (Reading::Commitment, Attribute::Vitality) => "When your pool is empty, your health pays for your skills.",
        (Reading::Absolute, Attribute::Knowledge) => "How much skill you can hold in mind at once.",
        (Reading::Contest, Attribute::Knowledge) => "Whoever strikes you rests longer behind each blow, and its skills take longer to be ready again, against its Intuition.",
        (Reading::Commitment, Attribute::Knowledge) => "Your hits are stronger the more skill load you have recharging. A parry that stops a blow counts as load for a while.",
        (Reading::Absolute, Attribute::Power) => "How hard your hits land.",
        (Reading::Contest, Attribute::Power) => "Your hits set back a skill your target is activating, against your target's Focus.",
        (Reading::Commitment, Attribute::Power) => "The longer a skill takes to activate, the stronger it is.",
        (Reading::Absolute, Attribute::Technique) => "How long the effects of your hits last.",
        (Reading::Contest, Attribute::Technique) => "Your hits roll toward the high end of their damage, against your target's Toughness.",
        (Reading::Commitment, Attribute::Technique) => "You can queue a skill sooner, and a queued skill activates faster.",
        (Reading::Absolute, Attribute::Talent) => "How much your pool holds.",
        (Reading::Contest, Attribute::Talent) => "You rest less behind your heavy swing, and your skills are ready again sooner, against your target's Study.",
        (Reading::Commitment, Attribute::Talent) => "You can move while you swing or use a skill, if slower, and your sprint goes on through both and your parries.",
        (Reading::Absolute, Attribute::Resolve) => "The fuller your pool, the less damage you take.",
        (Reading::Contest, Attribute::Resolve) => "A skill you are activating is set back less when you are hit, against your attacker's Impact.",
        (Reading::Commitment, Attribute::Resolve) => "Part of every blow is held back and taken over the next few seconds. Each hit you land forgives the last of it still to come.",
    }
}

/// Where a value from `-ceiling` to `+ceiling` sits along the bar, as a
/// percentage of its width.
fn attr_to_percent(value: i16, ceiling: i16) -> f32 {
    let range = ceiling as f32 * 2.0;
    ((value as f32 + ceiling as f32) / range * 100.0).clamp(0.0, 100.0)
}

/// Lays `node` over the bar from `left` on the negative side (vitality,
/// power, talent) to `right` on the positive (knowledge, technique,
/// resolve), on a bar reaching `ceiling` each way.
fn place_span(node: &mut Mut<Node>, left: u16, right: u16, ceiling: i16) {
    let left_percent = attr_to_percent(-(left as i16), ceiling);
    let right_percent = attr_to_percent(right as i16, ceiling);

    let (left, width) = (Val::Percent(left_percent), Val::Percent(right_percent - left_percent));
    if node.left != left || node.width != width {
        (node.left, node.width) = (left, width);
    }
}

/// Writes the apply label's budget counter, and colours it red while steps
/// are left to put in, which Enter will not apply without.
pub fn update_apply_label(
    state: Res<CharacterPanelState>,
    player_query: Query<&ActorAttributes, With<Actor>>,
    mut label_query: Query<(&mut BackgroundColor, &Children), With<ApplyRespecLabel>>,
    mut text_query: Query<&mut Text, With<ApplyLabelText>>,
) {
    if !state.visible {
        return;
    }

    let Ok(attrs) = player_query.single() else {
        return;
    };

    let Some(draft) = &state.pending_respec else {
        return; // No pending changes
    };

    let Ok((mut bg_color, children)) = label_query.single_mut() else {
        return;
    };

    let unallocated = ActorAttributes::held(attrs.total_level()).saturating_sub(ActorAttributes::invested(draft));

    for child in children.iter() {
        if let Ok(mut text) = text_query.get_mut(child) {
            let (now, color) = if unallocated > 0 {
                (format!("{unallocated} left"), Color::srgb(0.6, 0.3, 0.3))
            } else {
                ("apply".to_string(), Color::srgb(0.3, 0.7, 0.3))
            };
            if text.0 != now {
                text.0 = now;
            }
            bg_color.set_if_neq(BackgroundColor(color));
        }
    }
}

/// Marks the pair the digits act on: its section takes the cursor's colour,
/// as a bag's cursor row does.
pub fn update_pair_cursor(state: Res<CharacterPanelState>, mut sections: Query<(&PairSection, &mut BackgroundColor)>) {
    if !state.is_changed() {
        return;
    }
    for (section, mut background) in &mut sections {
        *background = BackgroundColor(if section.0 == state.pair { CURSOR_ROW } else { OTHER_ROW });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stats() -> impl Iterator<Item = Stat> {
        Attribute::ALL.into_iter().flat_map(|attribute| Reading::ALL.map(|reading| Stat { attribute, reading }))
    }

    #[test]
    fn every_attribute_is_read_three_ways_each_named_and_said_apart() {
        let names: std::collections::HashSet<_> = stats().map(Stat::name).collect();
        let said: std::collections::HashSet<_> = stats().map(describe).collect();
        assert_eq!((names.len(), said.len()), (18, 18));
        assert!(stats().all(|stat| describe(stat).ends_with('.') && describe(stat).is_ascii()));
        let axes = [Axis::VitalityKnowledge, Axis::PowerTechnique, Axis::TalentResolve];
        let ends: Vec<Attribute> = axes.iter().flat_map(|axis| [axis.ends().0, axis.ends().1]).collect();
        assert_eq!(ends, Attribute::ALL, "the axes pair the attributes in their own order");
        assert_eq!(axes.map(Axis::place), [0, 1, 2]);
    }

    #[test]
    fn an_absolute_holds_under_a_shift_that_moves_the_contest_and_the_commitment() {
        let tuning = Tuning::DEFAULT;
        let mut attrs = ActorAttributes::new(0, 0, 0, 0, 0, 0, -6, 12, 0);
        let read = |attrs: &ActorAttributes, attribute, reading| shown(attrs, Stat { attribute, reading }, &tuning);
        let before = Reading::ALL.map(|reading| read(&attrs, Attribute::Talent, reading));
        attrs.set_talent_resolve_shift(12);
        let after = Reading::ALL.map(|reading| read(&attrs, Attribute::Talent, reading));
        assert_eq!(before[0], after[0], "the absolute reads the reach");
        assert_ne!(before[1], after[1], "the contest reads the share as shifted");
        assert_ne!(before[2], after[2], "and the commitment its tiers");
    }

    #[test]
    fn a_build_with_no_step_placed_shows_every_stat() {
        let tuning = Tuning::DEFAULT;
        let fresh = ActorAttributes::default().at_level(ActorAttributes::STEPS);
        for stat in stats() {
            let said = shown(&fresh, stat, &tuning);
            assert!(!said.is_empty() && said.is_ascii(), "{stat:?}: {said}");
        }
        assert_eq!(shown(&fresh, Stat { attribute: Attribute::Power, reading: Reading::Commitment }, &tuning), "0 0 0  0/8");
    }
}
