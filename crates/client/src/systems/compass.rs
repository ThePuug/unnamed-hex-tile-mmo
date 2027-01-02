//! The compass: a rail across the top of the screen with nothing behind it,
//! centred on the bearing the camera looks along, a mark for every heading the
//! player can turn to. One press of a turn key moves it one mark. The six
//! tile-to-tile bearings' are longer, the eight winds have their letters, the
//! rail is red along the arc the viewed actor strikes within, and a pin stands at
//! each target's bearing and the player's home's, held at the end while it is
//! off the rail: the home's a house the colour of its fire, shown
//! while the player has one. The haven is where a player enters the
//! world and nothing more, and has no pin. The
//! rail itself is warmed while the player stands on ground a
//! hub holds. The nearest dens the server has told of, as many as
//! `Setting::DensShown`, stand at their bearings too, and drop off the
//! rail with the rest of what lies behind. A wagon stopped on the road
//! that the server has told of has a sign of its own, pale and held at the
//! end as the home's is, for as long as it waits.

use bevy::prelude::*;

use common_bevy::{
    components::{ally_target::AllyTarget, heading::*, position::VisualPosition, target::Target},
    resources::map::Map,
    settings::{Setting, Settings},
    systems::targeting::FACING_ARC,
};
use qrz::Qrz;

use crate::{
    components::{ViewHud, Viewed},
    plugins::{lettering::{self, Inked, CREAM, INK, THREAT}, signs::Sign, stone::Stone},
    resources::RenderOrigin,
    systems::{camera::CameraPose, places::Places, target_frame::{Lane, LANES}},
};

/// The strip's width and height, in px, and how far its top stands from the
/// window's.
const BAR_PX: f32 = 660.;
const BAR_HEIGHT_PX: f32 = 56.;
const TOP_PX: f32 = 8.;
/// Degrees of bearing the strip spans, half either side of its centre.
const SPAN_DEGREES: f32 = 180.;
const PX_PER_DEGREE: f32 = BAR_PX / SPAN_DEGREES;
/// Width of the column a bearing's mark and letters stand centred in.
const MARK_PX: f32 = 50.;
/// The pins' widths: a target's and a den's, each taller than wide, and the
/// side of a haven's sign.
const PIN_PX: f32 = 23.;
const DEN_PX: f32 = 17.;
const HAVEN_PX: f32 = 25.;
/// The rail, from the strip's top: its line, which the pins stand centred on, and
/// how thick it is within its ink, `INK_PX` wide.
const ROW_PX: f32 = 33.5;
const RAIL_PX: f32 = 8.;
const INK_PX: f32 = 1.5;

/// The rail's stone, and as it is warmed on a hub's ground.
const RAIL: Color = Color::srgb_u8(0xe0, 0xd9, 0xc9);
const RAIL_HELD: Color = Color::srgb_u8(0xf0, 0xb0, 0x60);
/// The arc ahead, its lit half and its dark one.
const AHEAD: [Color; 2] = [Color::srgb_u8(0xf0, 0x7c, 0x5e), Color::srgb_u8(0xd8, 0x55, 0x3a)];
/// A mark on the rail.
const TICK: Color = Color::srgb_u8(0xd9, 0xd2, 0xc2);
/// A den whose pack stands, and one cleared.
const DEN: Color = Color::srgb_u8(0x9c, 0x2c, 0x20);
const CLEARED: Color = Color::srgb_u8(0x8f, 0x87, 0x76);
/// A hearth's fire, and a wagon's cover.
const HEARTH: Color = Color::srgb_u8(0xff, 0x96, 0x3c);
const CANVAS: Color = Color::srgb_u8(0xeb, 0xe0, 0xc7);

/// The rail the marks stand on.
#[derive(Component)]
pub struct Rail;

/// What a node on the strip stands for, and so where it goes.
#[derive(Component, Clone, Copy)]
pub enum Mark {
    /// A fixed bearing, in degrees clockwise from north
    Bearing(f32),
    /// The arc the viewed actor strikes within, about its heading
    Facing,
    /// The target the viewed actor holds in a lane
    Pin(Lane),
    /// The den whose pack stands on a tile
    Den(Qrz),
    /// The hearth or tent the local player is at home at
    Home,
    /// A stopped wagon, by the tile it stands on
    Wagon(Qrz),
}

impl Mark {
    /// Its width on the strip, in px.
    fn px(self) -> f32 {
        match self {
            Mark::Bearing(_) => MARK_PX,
            Mark::Facing => 2. * FACING_ARC * PX_PER_DEGREE,
            Mark::Pin(_) => PIN_PX,
            Mark::Den(_) => DEN_PX,
            Mark::Home | Mark::Wagon(_) => HAVEN_PX,
        }
    }

    /// Whether it is held at the strip's edge while its bearing is off it.
    fn held(self) -> bool {
        matches!(self, Mark::Pin(_) | Mark::Home | Mark::Wagon(_))
    }
}

/// The node the dens' pins stand in, beneath every other pin.
#[derive(Component)]
pub struct DenPins;

/// The node the stopped wagons' pins stand in.
#[derive(Component)]
pub struct WagonPins;

/// The bearing in degrees clockwise from north of a ground-plane direction
/// given as (x, z), north at -z.
fn bearing(xz: Vec2) -> f32 {
    xz.x.atan2(-xz.y).to_degrees().rem_euclid(360.)
}

/// The bearing the camera looks along at orbit `yaw`, which runs
/// counter-clockwise from behind a player facing north.
fn view_bearing(yaw: f32) -> f32 {
    (-yaw).to_degrees().rem_euclid(360.)
}

/// Degrees from `view` to `bearing`, the shorter way round: negative left.
fn relative(bearing: f32, view: f32) -> f32 {
    let d = (bearing - view).rem_euclid(360.);
    if d > 180. { d - 360. } else { d }
}

/// Px from the strip's left edge of a bearing `rel` degrees off its centre.
fn px(rel: f32) -> f32 {
    BAR_PX / 2. + rel * PX_PER_DEGREE
}

pub fn setup(
    mut commands: Commands,
    query: Query<Entity, With<IsDefaultUiCamera>>,
) {
    let camera = query.single().expect("query did not return exactly one result");
    let whole = || Node { position_type: PositionType::Absolute, width: Val::Percent(100.), height: Val::Percent(100.), ..default() };
    let rail = |thick: f32| Node { position_type: PositionType::Absolute, top: Val::Px(ROW_PX - thick / 2.), width: Val::Percent(100.), height: Val::Px(thick), ..default() };

    commands.spawn((
        UiTargetCamera(camera),
        Node {
            position_type: PositionType::Absolute,
            width: Val::Percent(100.),
            top: Val::Px(TOP_PX),
            justify_content: JustifyContent::Center,
            ..default()
        },
        Pickable::IGNORE,
        ViewHud,
    ))
    .with_children(|parent| {
        parent.spawn(Node { width: Val::Px(BAR_PX), height: Val::Px(BAR_HEIGHT_PX), ..default() }).with_children(|bar| {
            for slot in 0..HEADING_SLOTS {
                spawn_bearing(bar, Heading::from_slot(slot));
            }
            bar.spawn((rail(RAIL_PX + 2. * INK_PX), Stone::Rail { colour: RAIL, share: 1.0 }, Rail));
            bar.spawn(Node { overflow: Overflow::clip(), ..rail(RAIL_PX) }).with_children(|rail| {
                rail.spawn((Node { position_type: PositionType::Absolute, width: Val::Px(Mark::Facing.px()), height: Val::Percent(100.), flex_direction: FlexDirection::Column, ..default() }, Mark::Facing)).with_children(|arc| {
                    for half in AHEAD {
                        arc.spawn((Node { width: Val::Percent(100.), height: Val::Percent(50.), ..default() }, BackgroundColor(half)));
                    }
                });
            });
            // Filled by `sync_dens`
            bar.spawn((whole(), DenPins));
            // Filled by `sync_wagons`
            bar.spawn((whole(), WagonPins));
            bar.spawn((Sign::Home, ImageNode { color: HEARTH, ..default() }, pin(Mark::Home)));
            for lane in LANES {
                bar.spawn((Stone::Hexagon(lane.colour()), pin(Mark::Pin(lane))));
            }
        });
    });
}

/// A heading's column: a mark down from the rail, longer on a tile-to-tile
/// bearing, and over the rail the letters of a wind.
fn spawn_bearing(bar: &mut ChildSpawnerCommands, heading: Heading) {
    let hex = heading.slot() % (HEADING_SLOTS / 6) == 0;
    let wind = HEADING_SLOTS / 8;
    let letters = (heading.slot() % wind == 0).then(|| ["N", "NE", "E", "SE", "S", "SW", "W", "NW"][(heading.slot() / wind) as usize]);
    bar.spawn((
        Node { position_type: PositionType::Absolute, width: Val::Px(MARK_PX), height: Val::Percent(100.), justify_content: JustifyContent::Center, ..default() },
        Mark::Bearing(heading.degrees()),
    ))
    .with_children(|column| {
        let (wide, long) = if hex { (3.5, 13.) } else { (2., 8.) };
        column.spawn((
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(ROW_PX),
                width: Val::Px(wide + 2. * INK_PX),
                height: Val::Px(long + INK_PX),
                border: UiRect::all(Val::Px(INK_PX)),
                ..default()
            },
            BackgroundColor(TICK),
            BorderColor::all(INK),
        ));
        if let Some(letters) = letters {
            column.spawn((
                Text::new(letters),
                lettering::heading(23.),
                TextLayout::no_wrap(),
                TextColor(if letters == "N" { THREAT } else { CREAM }),
                Inked,
                Node { height: Val::Px(ROW_PX - RAIL_PX), ..default() },
            ));
        }
    });
}

/// Where the pin of `mark` stands, hidden until `update` places it.
fn pin(mark: Mark) -> (Node, Visibility, Mark) {
    let wide = mark.px();
    let tall = match mark {
        // A hexagon on its point
        Mark::Pin(_) | Mark::Den(_) => wide * 1.16,
        _ => wide,
    };
    let node = Node { position_type: PositionType::Absolute, top: Val::Px(ROW_PX - tall / 2.), width: Val::Px(wide), height: Val::Px(tall), ..default() };
    (node, Visibility::Hidden, mark)
}

/// Stands a pin for each den the server has told of, anew whenever they
/// change: red while its pack stands, grey once cleared.
pub fn sync_dens(mut commands: Commands, places: Res<Places>, pins: Query<Entity, With<DenPins>>) {
    if !places.is_changed() {
        return;
    }
    let Ok(pins) = pins.single() else { return };
    commands.entity(pins).despawn_related::<Children>();
    commands.entity(pins).with_children(|pins| {
        for (at, look) in places.dens() {
            pins.spawn((Stone::Hexagon(if look.cleared { CLEARED } else { DEN }), pin(Mark::Den(at))));
        }
    });
}

/// Stands a pin for each stopped wagon the server has told of, anew
/// whenever they change.
pub fn sync_wagons(mut commands: Commands, stopped: Res<crate::systems::settlers::Stopped>, pins: Query<Entity, With<WagonPins>>) {
    if !stopped.is_changed() {
        return;
    }
    let Ok(pins) = pins.single() else { return };
    commands.entity(pins).despawn_related::<Children>();
    commands.entity(pins).with_children(|pins| {
        for &(q, r) in &stopped.0 {
            pins.spawn((Sign::Wagon, ImageNode { color: CANVAS, ..default() }, pin(Mark::Wagon(Qrz { q, r, z: 0 }))));
        }
    });
}

/// Slides every mark to its bearing off the camera's: a pin to its
/// target's, its den's or the player's home's from the viewed actor.
pub fn update(
    camera: Res<CameraPose>,
    map: Res<Map>,
    origin: Res<RenderOrigin>,
    home: Res<crate::systems::building::HomeHearth>,
    sheltered: Res<crate::systems::building::Sheltered>,
    settings: Res<Settings>,
    mut rail: Query<&mut Stone, With<Rail>>,
    viewed: Query<(&Heading, &VisualPosition, &Target, Option<&AllyTarget>), With<Viewed>>,
    positions: Query<&VisualPosition>,
    mut marks: Query<(&Mark, &mut Node, &mut Visibility)>,
) {
    if sheltered.is_changed() {
        for mut stone in &mut rail {
            *stone = Stone::Rail { colour: if sheltered.0 { RAIL_HELD } else { RAIL }, share: 1.0 };
        }
    }
    let view = view_bearing(camera.pose.yaw);
    let seer = viewed.single().ok();
    // Degrees off the strip's centre of a rendered point, from the viewed actor
    let toward = |to: Option<Vec3>| {
        let to = to? - seer?.1.current();
        let xz = Vec2::new(to.x, to.z);
        (xz.length_squared() > f32::EPSILON).then(|| relative(bearing(xz), view))
    };
    let sight = settings.get(Setting::DenSight) as f32 * 3f32.sqrt() * common::grid::HEX_RADIUS;
    let mut dens: Vec<(f32, Qrz)> = marks
        .iter()
        .filter_map(|(mark, ..)| {
            let &Mark::Den(tile) = mark else { return None };
            let to = origin.render_tile(&map, tile) - seer?.1.current();
            Some((Vec2::new(to.x, to.z).length_squared(), tile)).filter(|&(off, _)| off <= sight * sight)
        })
        .collect();
    let shown = settings.get(Setting::DensShown) as usize;
    if dens.len() > shown {
        dens.select_nth_unstable_by(shown, |a, b| a.0.total_cmp(&b.0));
        dens.truncate(shown);
    }
    for (&mark, mut node, mut visibility) in &mut marks {
        let rel = match mark {
            Mark::Den(tile) if !dens.iter().any(|&(_, near)| near == tile) => None,
            Mark::Bearing(degrees) => Some(relative(degrees, view)),
            Mark::Facing => seer.map(|(heading, ..)| relative(heading.degrees(), view)),
            Mark::Pin(lane) => toward(
                seer.and_then(|(_, _, target, ally)| positions.get(lane.held(target, ally)?).ok())
                    .map(VisualPosition::current),
            ),
            Mark::Den(tile) | Mark::Wagon(tile) => toward(Some(origin.render_tile(&map, tile))),
            Mark::Home => toward(home.0.map(|at| origin.render_tile(&map, at))),
        };
        // What stands on the rail is gone past its ends, and the arc ahead is cut there
        let Some(rel) = rel.filter(|rel| mark.held() || matches!(mark, Mark::Facing) || rel.abs() < SPAN_DEGREES / 2.) else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        visibility.set_if_neq(Visibility::Inherited);
        let half = mark.px() / 2.;
        let x = if mark.held() { px(rel).clamp(half + 2., BAR_PX - half - 2.) } else { px(rel) };
        let left = Val::Px(x - half);
        if node.left != left {
            node.left = left;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_heading_reads_its_own_bearing() {
        for slot in 0..HEADING_SLOTS {
            let heading = Heading::from_slot(slot);
            let read = bearing(heading.to_world_dir());
            assert!(relative(read, heading.degrees()).abs() < 1e-3, "slot {slot} read {read}");
        }
    }

    #[test]
    fn the_view_behind_a_heading_is_its_bearing() {
        // The orbit stop behind a heading turns counter-clockwise as the
        // heading turns clockwise.
        for slot in 0..HEADING_SLOTS {
            let heading = Heading::from_slot(slot);
            let yaw = ((HEADING_SLOTS - slot) % HEADING_SLOTS) as f32 * SLOT_DEGREES.to_radians();
            assert!(relative(view_bearing(yaw), heading.degrees()).abs() < 1e-3, "slot {slot}");
        }
    }

    #[test]
    fn relative_takes_the_short_way_round() {
        assert_eq!(relative(10., 350.), 20.);
        assert_eq!(relative(350., 10.), -20.);
        assert_eq!(relative(180., 0.), 180.);
    }
}
