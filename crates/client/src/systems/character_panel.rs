//! The character panel: what the player opens to see to its character, a slab of
//! its own at the left of the screen with a tab to each thing there is to see to,
//! and the tab of its attributes. It is as large whatever tab shows.

use bevy::prelude::*;

use common_bevy::{
    commitment::Commitment,
    components::{Actor, ActorAttributes, Attribute, Pair},
    gear,
};

use crate::plugins::{
    lettering::{heading, number, GOLD, INK},
    stone::{of_attribute, slab, Stone, CHOSEN, ON_CHOSEN},
};
use crate::systems::{bag_panel, cell::Pick, equipment_panel, inspect, keycap::{hint_row, keycap, Hint}, levels};
use common_bevy::{components::Experience, settings::Settings, tuning::Tuning};

/// The panel's tabs, stacked down its right side in this order.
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

/// What a pair's bar shows of it, between its two attributes: how far each
/// reaches, and how far each stands now.
#[derive(Clone, Component, Copy, Debug, PartialEq, Eq)]
pub enum Span {
    Reach(Axis),
    Now(Axis),
}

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

/// What a text of the tab says of the character, or of the draft of it.
#[derive(Clone, Component, Copy, Debug, PartialEq)]
pub enum Says {
    Level,
    Toward,
    Reach(Attribute),
    Now(Attribute),
    Stat(Stat),
    /// A stat only what is worn gives
    Worn(gear::Stat),
}

/// The stats no build gives
const WORN: [gear::Stat; 3] = [gear::Stat::Haste, gear::Stat::Precision, gear::Stat::Recovery];

/// A pair's section of the attributes tab, by the pair's place in a respec.
#[derive(Component)]
pub struct PairSection(pub usize);

/// What applies the respec: its key, shown while it would, and what it says.
#[derive(Component)]
pub struct ApplyRespecLabel;
#[derive(Component)]
pub struct ApplyKey;
#[derive(Component)]
pub struct ApplyLabelText;

/// Resource to track character panel visibility and the respec in hand
#[derive(Resource, Default)]
pub struct CharacterPanelState {
    pub visible: bool,
    pub tab: PanelTab,
    /// The row of the tab's list the digits look along.
    pub row: usize,
    /// What is looked at of it (`inspect`).
    pub looked: Option<Pick>,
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

    /// Shows `tab`, letting go of what was held in the one before.
    pub fn show(&mut self, tab: PanelTab) {
        self.tab = tab;
        self.row = 0;
        self.lets_go();
    }

    /// Closes the panel, dropping any respec not yet applied and what is held in
    /// its tab.
    pub fn close(&mut self) {
        self.visible = false;
        self.pending_respec = None;
        self.lets_go();
    }

    /// Lets go of what is looked at, or of the skill picked. Returns whether there
    /// was either.
    pub fn lets_go(&mut self) -> bool {
        self.looked.take().is_some() | self.picked.take().is_some()
    }

    /// The skill the bar's keys place rather than use: one picked while the
    /// skills tab shows.
    pub fn placing(&self) -> Option<common_bevy::message::AbilityType> {
        self.picked.filter(|_| self.visible && self.tab == PanelTab::Skills)
    }
}

pub const KEYCODE_CHARACTER_PANEL: KeyCode = KeyCode::KeyI;

/// Where the panels a player opens stand: under the clock and over the fight log.
pub const LEFT: f32 = 18.0;
pub const TOP: f32 = 76.0;
/// The row they stand in, side by side: one opened with another open stands past it
/// and never over it. Every panel opened over the world is a child of it, and has no
/// place of its own.
#[derive(Component)]
pub struct Panels;
/// How far one stands from the next, in px.
const APART: f32 = 10.0;

/// How tall what a tab shows may be, and how wide the strip of tabs is.
const TALL: f32 = 700.0;
const STRIP: f32 = 134.0;

/// Behind the pair the digits act on.
const LIT: Color = Color::srgba(1.0, 0.97, 0.88, 0.42);
/// A bar's spans: how far a pair reaches, and where it stands.
const REACHES: Color = Color::srgb_u8(0xcf, 0xc7, 0xb6);
/// What is wanting, on stone.
pub const WANTING: Color = Color::srgb_u8(0x7d, 0x24, 0x14);

fn words(text: impl Into<String>, size: f32) -> impl Bundle {
    (Text::new(text), TextFont { font_size: FontSize::Px(size), ..default() }, TextColor(INK))
}

/// A pair's section: its two attributes either side of its bar, and under each what
/// it is read as, a cell to a reading, which says what its stat gives while the
/// pointer rests on it (`help::Describes`).
fn pair(parent: &mut ChildSpawnerCommands, axis: Axis) {
    let (left, right) = axis.ends();
    let spread = || Node { align_items: AlignItems::Center, column_gap: Val::Px(10.), ..default() };
    let apart = || Node { justify_content: JustifyContent::SpaceBetween, ..spread() };
    parent
        .spawn((
            PairSection(axis.place()),
            Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(6.), padding: UiRect::axes(Val::Px(14.), Val::Px(9.)), ..default() },
            Stone::Plate(Color::NONE),
        ))
        .with_children(|section| {
            let gem = |line: &mut ChildSpawnerCommands, attribute: Attribute| {
                let (base, glow) = of_attribute(Some(attribute));
                line.spawn((Stone::Hexagon(base.mix(&glow, 0.35)), Node { width: Val::Px(24.), height: Val::Px(21.), ..default() }));
            };
            section.spawn(apart()).with_children(|title| {
                title.spawn(spread()).with_children(|end| {
                    gem(end, left);
                    end.spawn((Text::new(left.name()), heading(21.), TextColor(INK)));
                    end.spawn((Says::Reach(left), words("", 16.)));
                });
                title.spawn(spread()).with_children(|end| {
                    end.spawn((Says::Reach(right), words("", 16.)));
                    end.spawn((Text::new(right.name()), heading(21.), TextColor(INK)));
                    gem(end, right);
                });
            });
            section.spawn(spread()).with_children(|line| {
                let at = || Node { width: Val::Px(44.), justify_content: JustifyContent::Center, ..default() };
                let now = |attribute| (Says::Now(attribute), Text::default(), number(20.), TextColor(INK));
                line.spawn(at()).with_child(now(left));
                // The track, the ceiling out to either side (`ActorAttributes::ceiling`)
                line.spawn((Node { flex_grow: 1.0, height: Val::Px(21.), ..default() }, Stone::Rail { colour: REACHES, share: 0.0 })).with_children(|bar| {
                    let lies = |inset: f32| Node { position_type: PositionType::Absolute, top: Val::Px(inset), bottom: Val::Px(inset), ..default() };
                    bar.spawn((Span::Reach(axis), lies(3.), BackgroundColor(REACHES)));
                    bar.spawn((Span::Now(axis), lies(6.), BackgroundColor(GOLD)));
                    bar.spawn((Node { left: Val::Percent(50.), width: Val::Px(2.), margin: UiRect::left(Val::Px(-1.)), ..lies(1.) }, BackgroundColor(INK)));
                });
                line.spawn(at()).with_child(now(right));
            });
            section.spawn(Node { column_gap: Val::Px(36.), ..default() }).with_children(|read| {
                for attribute in [left, right] {
                    read.spawn(Node { flex_direction: FlexDirection::Column, flex_grow: 1.0, flex_basis: Val::Px(0.), ..default() }).with_children(|column| {
                        for reading in Reading::ALL {
                            let stat = Stat { attribute, reading };
                            reads(column, stat.name(), describe(stat), Says::Stat(stat));
                        }
                    });
                }
            });
        });
}

/// A stat's line: its name and what it stands at, and what it gives to the pointer.
fn reads(parent: &mut ChildSpawnerCommands, name: &str, gives: &str, says: Says) {
    parent
        .spawn((crate::systems::help::Describes(gives.to_string()), Node { justify_content: JustifyContent::SpaceBetween, flex_grow: 1.0, flex_basis: Val::Auto, padding: UiRect::vertical(Val::Px(1.)), ..default() }))
        .with_children(|line| {
            // The line takes the pointer, not its text
            line.spawn((words(name, 17.), Pickable::IGNORE));
            line.spawn((says, words("", 17.), Pickable::IGNORE));
        });
}

pub fn setup(mut commands: Commands, asset_server: Res<AssetServer>) {
    let panels = commands
        .spawn((
            Panels,
            Node { position_type: PositionType::Absolute, left: Val::Px(LEFT), top: Val::Px(TOP), column_gap: Val::Px(APART), align_items: AlignItems::FlexStart, ..default() },
            Pickable::IGNORE,
            ZIndex(1),
        ))
        .id();
    let panel = commands
        .spawn((
            CharacterPanel,
            slab(Node { display: Display::None, column_gap: Val::Px(20.), ..default() }),
            ChildOf(panels),
        ))
        .id();
    let content = commands.spawn((Node { flex_direction: FlexDirection::Column, width: Val::Px(inspect::WIDE), height: Val::Px(TALL), flex_shrink: 0.0, ..default() }, ChildOf(panel))).id();
    spawn_attributes(&mut commands, content);
    crate::systems::skills_panel::spawn_tab(&mut commands, content, &asset_server);
    equipment_panel::spawn_tab(&mut commands, content);
    crate::systems::mounts_panel::spawn_tab(&mut commands, content);
    bag_panel::spawn_tab(&mut commands, content);
    spawn_tab_strip(&mut commands, panel);
}

/// Spawns the tab of the attributes under `content`: the character's level, a
/// section to each pair, the stats only what is worn gives, and the keys, which are
/// laid out as a pair is drawn: spectrum over its bar, axis at its ends, shift along
/// it.
fn spawn_attributes(commands: &mut Commands, content: Entity) {
    commands
        .spawn((TabContent(PanelTab::Attributes), Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(7.), ..default() }, ChildOf(content)))
        .with_children(|tab| {
            tab.spawn(Node { margin: UiRect::left(Val::Px(14.)), align_items: AlignItems::Baseline, column_gap: Val::Px(14.), ..default() }).with_children(|line| {
                line.spawn((Says::Level, Text::default(), heading(25.), TextColor(INK)));
                line.spawn((Says::Toward, words("", 17.)));
            });
            for axis in [Axis::VitalityKnowledge, Axis::PowerTechnique, Axis::TalentResolve] {
                pair(tab, axis);
            }
            tab.spawn(Node { column_gap: Val::Px(36.), padding: UiRect::horizontal(Val::Px(14.)), margin: UiRect::vertical(Val::Px(4.)), ..default() }).with_children(|row| {
                for stat in WORN {
                    row.spawn(Node { flex_grow: 1.0, flex_basis: Val::Px(0.), ..default() }).with_children(|at| reads(at, stat.name(), describe_worn(stat), Says::Worn(stat)));
                }
            });
            hint_row(tab, None, &[
                Hint::either(&crate::caps!([KeyCode::Numpad7, KeyCode::Numpad9]), "spectrum -/+"),
                Hint::either(&crate::caps!([KeyCode::Numpad4, KeyCode::Numpad6]), "axis left/right"),
                Hint::either(&crate::caps!([KeyCode::Numpad1, KeyCode::Numpad3]), "shift left/right"),
            ]);
            tab.spawn(Node { align_items: AlignItems::Center, column_gap: Val::Px(12.), ..default() }).with_children(|row| {
                hint_row(row, None, &[Hint::key(crate::cap!(KeyCode::NumpadDecimal), "next pair")]);
                // Hidden until a respec is in hand or a step is left to put in
                row.spawn((ApplyRespecLabel, Node { column_gap: Val::Px(5.), align_items: AlignItems::Center, ..default() }, Visibility::Hidden)).with_children(|label| {
                    label.spawn((ApplyKey, Node::default())).with_children(|at| drop(keycap(at, crate::cap!(KeyCode::NumpadEnter))));
                    label.spawn((ApplyLabelText, words("apply", 17.)));
                });
            });
        });
}

/// Opens and shuts the panel on its key.
pub fn toggle_panel(mut keys: crate::systems::help::Keys, mut state: ResMut<CharacterPanelState>) {
    if keys.world().pressed(KEYCODE_CHARACTER_PANEL, "Open or close the character panel") {
        if state.visible {
            state.close();
        } else {
            state.visible = true;
        }
    }
}

/// Closes the panel as the character it is of is gone.
pub fn part(_: On<crate::plugins::shell::Parted>, mut state: ResMut<CharacterPanelState>) {
    state.close();
}

/// A tab's plate in the strip, dark while it is open, and its word.
#[derive(Component)]
pub struct TabFrame(pub PanelTab);

/// What the foot of the strip says 0 does, while nothing else on the panel does.
#[derive(Component)]
pub struct Foot;

fn spawn_tab_strip(commands: &mut Commands, panel: Entity) {
    commands.spawn((Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(6.), width: Val::Px(STRIP), flex_shrink: 0.0, ..default() }, ChildOf(panel))).with_children(|strip| {
        // The key to the tab above stands over the tabs, and the key to the one below under them
        strip.spawn(Node::default()).with_children(|at| drop(keycap(at, crate::cap!(KeyCode::NumpadSubtract))));
        for tab in PanelTab::ALL {
            strip
                .spawn((TabFrame(tab), Node { padding: UiRect::axes(Val::Px(12.), Val::Px(8.)), ..default() }, Stone::Plate(Color::NONE)))
                .with_child((TabLabel(tab), Text::new(tab.name()), heading(21.0), TextColor(INK)));
        }
        strip.spawn(Node::default()).with_children(|at| drop(keycap(at, crate::cap!(KeyCode::NumpadAdd))));
        strip.spawn(Node { flex_grow: 1.0, ..default() });
        strip.spawn((Foot, Node::default())).with_children(|foot| hint_row(foot, None, &[Hint::key(crate::cap!(crate::systems::gathering::KEYCODE_CLOSE), "close")]));
    });
}

/// Shows the panel while it is open, and in it the chosen tab's content, darkens the
/// tab's plate and gilds its word.
pub fn update_tabs(
    state: Res<CharacterPanelState>,
    mut panel: Single<&mut Node, (With<CharacterPanel>, Without<TabContent>)>,
    mut contents: Query<(&TabContent, &mut Node)>,
    mut frames: Query<(&TabFrame, &mut Stone)>,
    mut labels: Query<(&TabLabel, &mut TextColor)>,
    mut foot: Query<&mut Visibility, With<Foot>>,
) {
    if !state.is_changed() {
        return;
    }
    let display = if state.visible { Display::Flex } else { Display::None };
    if panel.display != display {
        panel.display = display;
    }
    for (content, mut node) in &mut contents {
        let display = if content.0 == state.tab { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
    }
    for (frame, mut stone) in &mut frames {
        stone.set_if_neq(Stone::Plate(if frame.0 == state.tab { CHOSEN } else { Color::NONE }));
    }
    for (label, mut colour) in &mut labels {
        colour.set_if_neq(TextColor(if label.0 == state.tab { ON_CHOSEN } else { INK }));
    }
    for mut visibility in &mut foot {
        visibility.set_if_neq(if state.looked.is_some() { Visibility::Hidden } else { Visibility::Inherited });
    }
}

/// Writes what the tab says of the character, or of the draft in hand, and lays its
/// pairs along their bars, while the panel shows.
pub fn update_attributes(
    (tuning, settings): (Res<Tuning>, Res<Settings>),
    state: Res<CharacterPanelState>,
    player: Query<(&ActorAttributes, Option<&Experience>), With<Actor>>,
    mut texts: Query<(&Says, &mut Text)>,
    mut spans: Query<(&Span, &mut Node)>,
) {
    if !state.visible || state.tab != PanelTab::Attributes {
        return;
    }
    let Ok((own, experience)) = player.single() else { return };
    let mut attrs = own.clone();
    if let Some(draft) = state.pending_respec {
        attrs.apply_respec(draft);
    }
    // The bar spans the actual character's ceiling, not the draft's, so its
    // scale holds still while a draft is laid out
    let ceiling = own.ceiling() as i16;
    for (span, mut node) in &mut spans {
        let (axis, of): (Axis, fn(&ActorAttributes, Attribute) -> u16) = match *span {
            Span::Reach(axis) => (axis, ActorAttributes::reach),
            Span::Now(axis) => (axis, ActorAttributes::value),
        };
        let (left, right) = axis.ends();
        place_span(&mut node, of(&attrs, left), of(&attrs, right), ceiling);
    }
    for (says, mut text) in &mut texts {
        let now = match *says {
            Says::Level => format!("Level {}", own.total_level()),
            Says::Toward => levels::told(own.total_level(), experience, &settings),
            Says::Reach(attribute) => format!("reaches {}", attrs.reach(attribute)),
            Says::Now(attribute) => attrs.value(attribute).to_string(),
            Says::Stat(stat) => shown(&attrs, stat, &tuning),
            Says::Worn(stat) => format!("+{:.0}%", attrs.gear().adds(&tuning, stat) * 100.0),
        };
        // One that says what it did is not written: it would be shaped again,
        // and the panel laid out
        if text.0 != now {
            text.0 = now;
        }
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

/// Says what Enter applies, or how many steps are left to put in, which it will not
/// apply without.
pub fn update_apply_label(
    state: Res<CharacterPanelState>,
    player: Query<&ActorAttributes, With<Actor>>,
    mut says: Single<(&mut Text, &mut TextColor), With<ApplyLabelText>>,
    mut key: Single<&mut Node, With<ApplyKey>>,
) {
    if !state.visible {
        return;
    }
    let Ok(attrs) = player.single() else { return };
    let own = attrs.pairs();
    let left = ActorAttributes::unplaced(state.pending_respec.as_ref().unwrap_or(&own), attrs.total_level());
    let (now, colour, display) = if left > 0 { (format!("{left} left to place"), WANTING, Display::None) } else { ("apply".to_string(), INK, Display::Flex) };
    let (text, tint) = &mut *says;
    if text.0 != now {
        text.0 = now;
    }
    tint.set_if_neq(TextColor(colour));
    if key.display != display {
        key.display = display;
    }
}

/// Lights the pair the digits act on.
pub fn update_pair_cursor(state: Res<CharacterPanelState>, mut sections: Query<(&PairSection, &mut Stone)>) {
    if !state.is_changed() {
        return;
    }
    for (section, mut stone) in &mut sections {
        stone.set_if_neq(Stone::Plate(if section.0 == state.pair { LIT } else { Color::NONE }));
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
