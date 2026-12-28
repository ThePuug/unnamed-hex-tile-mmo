//! The gameplay camera: near behind the player, turned the way they head,
//! backing off to the far shot where the land falls away about them and
//! coming down to look up a climb. Only a glance moves it: the [`Look`]
//! laid over the level pose while the look key is held, gone when it is
//! let go.
//!
//! What the land asks for is read once for each tile the player comes to
//! and each heading they turn to ([`Land`]), and the camera trails it
//! ([`Trailing`]): it never takes a step the land takes. What stands
//! between it and the player is trailed too, and a tree moves nothing.
//! Only rock and water about the camera itself move it at once.

use bevy::{core_pipeline::prepass::DepthPrepass, pbr::{DistanceFog, FogFalloff}, prelude::*};
use crate::plugins::water::SEA_LEVEL_Y;
use crate::resources::RenderOrigin;
use crate::systems::{closeup::CloseupCamera, ease, following_turn};
use std::{collections::HashSet, f32::consts::PI};

use bevy::render::view::{ColorGrading, ColorGradingGlobal};
use crate::plugins::{diagnostics::DiagnosticsState, ink::Ink, vignette::VignetteSettings};
use common_bevy::{
    components::{heading::{Heading, HEADING_SLOTS}, position::VisualPosition, status::Status, *},
    resources::map::Map,
    settings::{Setting, Settings},
    systems::movement::{glide_fall, roof_y_under, solid_extent, standing_y, surface_y_from, water_y_under},
};

/// Orbit stops: one per heading, so the camera can stand behind any.
pub const ORBIT_STOPS: usize = HEADING_SLOTS as usize;
/// Angular separation between orbit stops.
const ORBIT_STEP: f32 = 2.0 * PI / ORBIT_STOPS as f32;
/// Exponential decay constant of the yaw's easing at whole turn pace: slow
/// enough that the heading's steps blend into one turn, quick enough to lag
/// it by a stop or two at most ([`following_turn`]).
const YAW_EASE: f32 = 8.0;
/// Exponential decay constant of the glance easing in over the pose and
/// back out of it.
const GLANCE_EASE: f32 = 4.0;
/// Threshold below which the yaw's easing snaps to its target.
const SNAP_THRESHOLD: f32 = 0.005;

// Re-export canonical camera constants from common.
pub use common::camera::{CAMERA_DISTANCE, MAX_GAMEPLAY_FOV, camera_height};

/// The lenses of the near pose and the far shot. How far off each stands
/// and how high are settings (`common::settings::Subject::Camera`).
const NEAR_FOV: f32 = 45_f32.to_radians();
const FAR_FOV: f32 = 38_f32.to_radians();
/// How tall a body stands that declares no height: a person's.
const STANDING_WU: f32 = 2.0;
/// The highest the boom is lifted to clear what stands on it.
const LIFT_ELEVATION: f32 = 55_f32.to_radians();
/// How far below the frame's centre the player stands, as a fraction of
/// the half-height: the look point is that much ahead on the ground. And
/// how far above it the crest of a climb stands, the same, so the frame
/// points up the climb with sky over it.
const PLAYER_DROP: f32 = 1.0 / 3.0;
/// How far below the frame's centre a player locked on a foe stands, as a
/// share of the half-height.
const FIGHT_DROP: f32 = 0.05;
const CREST_RISE: f32 = 1.0 / 3.0;
/// The widest the lens opens to hold rising ground in the frame, and the
/// rise ahead at which the frame has fully committed to the pose that
/// holds it.
const HILL_FOV: f32 = 60_f32.to_radians();
const HILL_GRADE: f32 = 25_f32.to_radians();
/// The plane the camera sweeps on is that of the ground ahead of the
/// player: the steepest it is allowed to tilt, short of the angle of repose
/// so a brink does not flip it.
const TILT_MAX: f32 = 30_f32.to_radians();
/// The lowest the frame looks under a glider, however far below it the land
/// lies.
const GLIDE_DOWN: f32 = 35_f32.to_radians();
/// As rock draws the boom in short of the near pose's, the rig slides this
/// far over the player's right shoulder so the player does not fill the
/// frame.
const SHOULDER_WU: f32 = 1.2;
/// The glance: how fast the held look keys turn and raise the view, in
/// radians a second; the highest a lowered look stands the camera over the
/// player; and, raised past the eye, the further rise over which the lens
/// opens to the hill's and the player sinks toward the frame's bottom edge.
const LOOK_TURN_RATE: f32 = 120_f32.to_radians();
const LOOK_RAISE_RATE: f32 = 60_f32.to_radians();
const LOOK_OVERHEAD: f32 = 70_f32.to_radians();
const LOOK_SKY: f32 = 20_f32.to_radians();
const LOOK_DROP: f32 = 0.85;
/// Ground distances around the player at which the land is read for its
/// plane, in world units, in each of six directions, for the near pose's
/// boom and the far shot's: a short boom stands on the ground at the
/// player's feet and not on the hillside around it.
const NEAR_TILT_RINGS_WU: [f32; 2] = [8.0, 17.0];
const FAR_TILT_RINGS_WU: [f32; 2] = [20.0, 45.0];
/// How far about the player, in tiles, the ground they can come to is
/// looked over, and the shares of all the ground there between which it goes
/// from narrow, a ledge's or a ravine's, to wide.
const FOOTING_TILES: i32 = 10;
const FOOTING_NARROW: f32 = 0.25;
const FOOTING_WIDE: f32 = 0.45;
/// How much of the spread of the ground they can come to holds its plane to
/// level: a ledge a few tiles across says little of the way across it.
const FOOTING_LEVEL: f32 = 0.1;
/// Exponential decay constants of what the camera trails, each gone
/// through twice ([`Trailing`]): the pose and the plane; the lift over
/// the ground behind; and the height of the player's eye, slow enough that
/// a jump or a ledge is the player's in the frame and not the frame's. The
/// boom's length has a lag of its own (`Setting::CameraLag`), the slowest,
/// since it is the whole picture's size.
const POSE_EASE: f32 = 3.0;
const LIFT_EASE: f32 = 6.0;
const HEIGHT_EASE: f32 = 7.0;
/// And of the share of the boom rock leaves clear before the player: in as
/// it hides them, and out, slower, as it lets them be seen.
const HIDDEN_EASE: f32 = 6.0;
const SEEN_EASE: f32 = 2.5;
/// The furthest the player's eye leaves the height the camera trails it
/// at, as a share of the boom: a fall keeps the player in the frame.
const HEIGHT_SLACK: f32 = 0.2;
/// How far over the ground, in levels, the land is still read from it: past
/// the top of a jump.
const HOP_LEVELS: i32 = common::grid::JUMP as i32 + 1;
/// A player further off than this from one frame to the next, in tiles, was
/// put there: the camera is there at once.
const CUT_TILES: i32 = 8;

/// The haze at noon: the one colour the weather's air fades everything
/// toward, and the sky at the horizon under it. `world::update` lights
/// both by the sun and moon through the day, the sky in the sun's tint
/// and the haze in a share of it.
pub const HAZE_COLOR: Color = Color::linear_rgb(0.50, 0.66, 0.90);
/// Distance fog to the haze, for the camera: none in clear air, where
/// the world's curve ends the land, and as thick as the weather makes it
/// (`world::update`).
fn haze() -> DistanceFog {
    DistanceFog {
        color: HAZE_COLOR,
        falloff: FogFalloff::Exponential { density: 0.0 },
        ..default()
    }
}

/// A camera pose. The camera stands at the end of the boom behind the
/// player's eye along the yaw, at the height of the ground's plane
/// through the eye there plus the boom's `elevation`, never negative, and
/// looks along the yaw through a lens of `fov` with the player a third of
/// the way down the frame. The sweep is an ellipse on the plane: the
/// boom's reach on the ground holds and the height follows the slope.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    /// Radians counter-clockwise from behind a player facing north.
    pub yaw: f32,
    pub elevation: f32,
    pub fov: f32,
    /// The boom's length as a share of its full length.
    pub reach: f32,
    /// How far below the frame's centre the player stands, as a fraction
    /// of the half-height.
    pub drop: f32,
}

/// The plane of the ground ahead as a gradient: its rise per unit
/// of run in world x and z. Zero is level.
pub type Tilt = Vec2;

impl Pose {
    /// Where the camera stands behind a body `tall` on ground that asks for
    /// nothing else.
    fn near(yaw: f32, tall: f32, settings: &Settings) -> Self {
        let elevation = (settings.get(Setting::CameraNearAngle) as f32).to_radians();
        let reach = (settings.share(Setting::CameraNear) * tall / CAMERA_DISTANCE).min(1.0);
        Pose { yaw, elevation, fov: NEAR_FOV, reach, drop: PLAYER_DROP }
    }

    /// The far shot: with the player in the lower third the frame looks
    /// down over a cliff's edge and out across the land.
    fn far(yaw: f32, settings: &Settings) -> Self {
        let elevation = (settings.get(Setting::CameraFarAngle) as f32).to_radians();
        Pose { yaw, elevation, fov: FAR_FOV, reach: settings.get(Setting::CameraFar) as f32 / CAMERA_DISTANCE, drop: PLAYER_DROP }
    }

    /// This pose, the land's, drawn back and up for a player `tall` that is
    /// locked on a foe: over its head, with the foe before it in the frame,
    /// and both clear of what is drawn along the frame's foot. No nearer and
    /// no lower than the land has it.
    fn fight(self, tall: f32, settings: &Settings) -> Self {
        let elevation = (settings.get(Setting::CameraFightAngle) as f32).to_radians();
        let reach = (settings.share(Setting::CameraFight) * tall / CAMERA_DISTANCE).min(1.0);
        Pose { elevation: self.elevation.max(elevation), reach: self.reach.max(reach), drop: FIGHT_DROP, ..self }
    }

    /// This pose brought down to hold a climb of `up` ahead: the elevation
    /// that puts the crest its rise above the frame's centre on ground of
    /// `tilt`, no higher than this pose's and never below the eye, the
    /// lens opening for what the elevation cannot reach. On a slope the
    /// plane has already brought the camera down, so the same climb asks
    /// less.
    fn hill(self, up: f32, tilt: Tilt) -> Self {
        let crest = (self.drop + CREST_RISE) * self.fov / 2.0;
        let elevation = ((crest - up).tan() - tilt.dot(self.back())).atan().clamp(0.0, self.elevation);
        Pose { elevation, ..self }
    }

    /// This pose `t` of the way to `to`, the yaw kept.
    fn toward(self, to: Pose, t: f32) -> Self {
        Pose {
            elevation: self.elevation.lerp(to.elevation, t),
            fov: self.fov.lerp(to.fov, t),
            reach: self.reach.lerp(to.reach, t),
            drop: self.drop.lerp(to.drop, t),
            ..self
        }
    }

    /// The raises a look may lay over this pose, lowest first: down to
    /// the camera overhead, up past the eye by the sky's rise.
    fn raises(&self) -> (f32, f32) {
        (self.elevation - LOOK_OVERHEAD.max(self.elevation), self.elevation + LOOK_SKY)
    }

    /// This pose looked `raise` up from, negative down, within
    /// [`Self::raises`]: the boom lowered toward the eye, and past it the
    /// lens opening toward the hill's and the player sinking toward the
    /// frame's bottom edge, so the frame turns up to the sky; or raised
    /// toward overhead, looking down on the ground about the player.
    fn looked(self, raise: f32) -> Self {
        let elevation = self.elevation - raise;
        let past = (-elevation / LOOK_SKY).clamp(0.0, 1.0);
        Pose {
            elevation: elevation.max(0.0),
            fov: self.fov.lerp(HILL_FOV.max(self.fov), past),
            drop: self.drop.lerp(LOOK_DROP, past),
            ..self
        }
    }

    /// The direction from the player to the camera on the ground.
    fn back(&self) -> Vec2 {
        let (sin, cos) = self.yaw.sin_cos();
        Vec2::new(sin, cos)
    }

    /// The boom's length.
    fn boom(&self) -> f32 {
        CAMERA_DISTANCE * self.reach
    }

    /// Where the camera stands relative to the player's eye on ground of
    /// `tilt`: the boom's length back on the ground, and up by the plane's
    /// rise there plus the elevation. So behind a player facing up a slope
    /// the camera stands low and near, facing down it high and far.
    fn offset(&self, tilt: Tilt) -> Vec3 {
        let back = self.back();
        let boom = self.boom();
        let rise = self.elevation.tan() + tilt.dot(back);
        Vec3::new(back.x * boom, boom * rise, back.y * boom)
    }

    /// The rig's slide over the player's right shoulder for a camera
    /// `reach` back on the ground where the near pose's boom is `near`:
    /// nothing there and past it, growing as rock draws the camera in.
    fn shift(&self, reach: f32, near: f32) -> Vec3 {
        let back = self.back();
        Vec3::new(back.y, 0.0, -back.x) * (SHOULDER_WU * (1.0 - reach / near).max(0.0))
    }

    /// The camera's depression down to the player: negative looking up.
    fn down(&self, tilt: Tilt) -> f32 {
        let offset = self.offset(tilt);
        offset.y.atan2(offset.xz().length())
    }

    /// The frame's tilt below the horizontal: the player its drop of the
    /// way from the frame's centre to its bottom edge.
    fn pitch(&self, tilt: Tilt) -> f32 {
        self.down(tilt) - self.drop * self.fov / 2.0
    }

    /// Where the camera stands and looks, for a player whose eye is at
    /// `eye` on ground of `tilt`, before the slide over the shoulder.
    fn transform(&self, eye: Vec3, tilt: Tilt) -> Transform {
        let back = self.back();
        let pitch = self.pitch(tilt);
        let forward = Vec3::new(-back.x * pitch.cos(), -pitch.sin(), -back.y * pitch.cos());
        Transform::from_translation(eye + self.offset(tilt)).looking_to(forward, Vec3::Y)
    }
}

/// A value trailing another by [`ease`] twice over: it sets off and arrives
/// gently however the other steps, and stands still once it is there.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Trailing {
    lead: f32,
    at: f32,
}

impl Trailing {
    fn at(value: f32) -> Self {
        Trailing { lead: value, at: value }
    }

    /// The value after trailing `to` for `dt` by the decay constant `k`, two
    /// over which it is behind a steady change.
    fn follow(&mut self, to: f32, k: f32, dt: f32) -> f32 {
        self.lead = ease(self.lead, to, k, dt);
        self.at = ease(self.at, self.lead, k, dt);
        self.at
    }
}

/// What the camera trails: the pose the land asks for, its reach as a
/// logarithm so the picture grows and shrinks evenly, and the plane; the
/// lift; the height of the player's eye; and the share of the boom that
/// rock leaves clear.
#[derive(Clone, Copy, Debug)]
struct Trail {
    elevation: Trailing,
    fov: Trailing,
    reach: Trailing,
    tilt: [Trailing; 2],
    drop: Trailing,
    lift: Trailing,
    height: Trailing,
    clear: Trailing,
}

/// The camera as it stands: the pose it is at, and what of the ground put
/// it there.
#[derive(Resource)]
pub struct CameraPose {
    pub pose: Pose,
    /// How steeply the ground ahead climbs, in radians.
    pub climb: f32,
    /// The plane of the ground ahead of the player: what the camera sweeps on.
    pub tilt: Tilt,
    /// The fraction of the boom the camera stands at.
    pub clearance: f32,
    /// How far the glance is laid over the pose, none to whole, and how
    /// far it is raised, each eased after the held look.
    level: f32,
    raise: f32,
    /// The tile the player was last at.
    here: qrz::Qrz,
    /// What was read of the land last, and the tile, the heading stop, the
    /// map's revision, the player's height, whether it glides and the
    /// settings it was read for.
    land: Option<Land>,
    read: Option<(qrz::Qrz, usize, u64, f32, bool, Settings)>,
    trail: Option<Trail>,
}

impl Default for CameraPose {
    fn default() -> Self {
        CameraPose { pose: Pose::near(0.0, STANDING_WU, &Settings::default()), climb: 0.0, tilt: Vec2::ZERO, clearance: 1.0, level: 0.0, raise: 0.0, here: default(), land: None, read: None, trail: None }
    }
}

/// How near the camera what stands on the ground is faded away, in world
/// units: a boom drawn in among crowns would otherwise show their insides
/// at the near plane.
pub const NEAR_FADE_RADIUS: f32 = 2.5;

/// The yaw of the orbit stop behind `heading`, in radians: 0 behind a
/// player facing north, counter-clockwise from there.
fn stop_yaw(heading: Heading) -> f32 {
    ((ORBIT_STOPS - heading.slot() as usize) % ORBIT_STOPS) as f32 * ORBIT_STEP
}

/// What is placed from where the camera, or an actor as it is drawn, stands
/// this frame: once Update has moved them, and before the frame's
/// transforms are settled.
#[derive(SystemSet, Clone, Debug, Eq, Hash, PartialEq)]
pub struct Follows;

/// The glance while the look key is held: the view turned and raised from
/// the near pose on a level plane, whatever the ground, so a look reaches as
/// far up and down on a slope as on a plain. Released, it is nothing at
/// once, and the camera eases back at its own pace.
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// Whether the look key is held: the pose is level while it is.
    pub held: bool,
    /// Radians the view is turned from behind the heading, counter-clockwise
    /// as the yaw, within half a turn either way.
    pub yaw: f32,
    /// Radians the view is raised, negative lowered: the camera holds it
    /// to what its pose allows (`Pose::raises`).
    pub raise: f32,
}

impl Look {
    /// The look turned and raised by the held look keys over `dt`
    /// seconds: `keys.x` right, `keys.y` up, each -1, 0 or 1.
    pub fn moved(self, keys: Vec2, dt: f32) -> Self {
        Look {
            held: true,
            yaw: angle_diff(0.0, self.yaw - keys.x * LOOK_TURN_RATE * dt),
            raise: self.raise + keys.y * LOOK_RAISE_RATE * dt,
        }
    }
}

/// Shortest signed angle from `from` to `to` on the unit circle.
fn angle_diff(from: f32, to: f32) -> f32 {
    let d = (to - from).rem_euclid(2.0 * PI);
    if d > PI { d - 2.0 * PI } else { d }
}

pub fn setup(
    mut commands: Commands,
) {
    commands.init_resource::<CameraPose>();
    commands.insert_resource(ClearColor(HAZE_COLOR));

    commands.spawn((
        Camera3d::default(),
        Projection::from(PerspectiveProjection {
            fov: NEAR_FOV,
            // Near enough that the boom's ground clearance, which cannot be
            // less, leaves a pose room beneath the eye. Reverse-z float
            // depth, so precision does not depend on it.
            near: 0.25,
            // Culling only: the projection is infinite reverse-z. Past the
            // reach, so the coarsest band is drawn to its edge.
            far: common_bevy::summary::reach_wu() * 1.5,
            ..default()
        }),
        Transform::default(),
        Actor,
        // Every UI node is drawn by the world's camera: the closeup's draws
        // into a texture.
        IsDefaultUiCamera,
        VignetteSettings::default(),
        haze(),
        // Depth first, so the terrain's fragment shader runs once per pixel
        // that shows and never for one another tile covers.
        DepthPrepass,
        Ink::default(),
        grade(),
    ));
}

/// The look's grade: bright colour, cooled toward blue. Every draw is
/// graded by the view's tone mapping, the forest's own draws included, so
/// this is the one place the palette is turned.
pub fn grade() -> ColorGrading {
    ColorGrading {
        global: ColorGradingGlobal {
            temperature: -0.08,
            post_saturation: 1.15,
            ..default()
        },
        ..default()
    }
}

/// The height of what is seen at the tile whose ground is `floor`: its
/// standing level, or the water over it where that lies higher. What the
/// view is posed by, since a sea is looked at across its surface and
/// never down at its bed.
fn seen_y(floor: qrz::Qrz, map: &Map) -> f32 {
    standing_y(floor, map).max(water_over_y(qrz::Qrz { z: 0, ..floor }, Vec2::ZERO, floor, map))
}

/// The height of the water's surface over the tile at `floor`, at `xz` from
/// the centre of `tile`, one at `z = 0`: as it is drawn and floats a body
/// (`water_y_under`), under a roof as in the open, and the sea's where no
/// river or lake stands higher.
fn water_over_y(tile: qrz::Qrz, xz: Vec2, floor: qrz::Qrz, map: &Map) -> f32 {
    water_y_under(tile, xz, floor, map).unwrap_or(SEA_LEVEL_Y)
}

/// The height the rock over the tile at `floor` begins at, at `xz` from the
/// centre of `tile`, one at `z = 0`, as it is drawn (`roof_y_under`): none
/// over open ground.
fn roof_y(tile: qrz::Qrz, xz: Vec2, floor: qrz::Qrz, map: &Map) -> f32 {
    roof_y_under(tile, xz, floor, map).unwrap_or(f32::INFINITY)
}

/// In how many steps a ray is marched against the loaded tiles: spaced as
/// squares, dense near and sparse far.
const MARCH_STEPS: u32 = 12;

/// Whether a ray from `from` along the unit `dir` meets the terrain within
/// `reach`, the ground under it or the rock over it, or, where `wooded`,
/// what stands on the ground: `Err(())` when it crosses ground that is not
/// loaded before meeting any. Read against the tiles' standing heights, or
/// the water over them, so a slope reads at the resolution of its tiles.
/// The ray is in rendered coordinates, read on the map through `origin`.
fn meets(from: Vec3, dir: Vec3, reach: f32, wooded: bool, map: &Map, origin: &RenderOrigin) -> Result<bool, ()> {
    for i in 1..=MARCH_STEPS {
        let f = i as f32 / MARCH_STEPS as f32;
        let at = from + dir * (reach * f * f);
        let here = origin.tile_at(map, at);
        let Some(floor) = map.stood(here) else { return Err(()) };
        let top = seen_y(floor, map) + if wooded { tallest_on(floor, map) } else { 0.0 };
        if at.y <= top || at.y >= roof_y(origin.tile(), at.xz(), floor, map) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Ground distance ahead the rays that read a climb reach: the player's next
/// few seconds, since an island has a hill somewhere ahead whichever way they
/// face. And the sweep of yaw offsets either side of the heading, inside the
/// frame at any lens, and the fan of elevations they are cast at.
const AHEAD_REACH_WU: f32 = 60.0;
const SWEEP_RAYS: i32 = 1;
const SWEEP_STEP: f32 = 20_f32.to_radians();
const FAN_RAYS: u32 = 8;
const FAN_STEP: f32 = 5_f32.to_radians();
/// Elevation of the lowest ray of the fan: the one that flying free to
/// the reach makes the ground no climb. A little above level, so a plain
/// that rises gently is none.
const OPEN_ELEVATION: f32 = 3_f32.to_radians();
/// Height of the eye the sensor rays are cast from, over the feet.
const EYE_HEIGHT: f32 = 1.5;
/// How far over the eye the boom starts: as high as clears any ledge a jump
/// does, so one at the player's back never draws the camera in.
const HEAD_OVER_EYE: f32 = common::grid::JUMP as f32 * common::grid::RISE + BOOM_CLEARANCE - EYE_HEIGHT;

/// The bearings about the player the land is looked out over, how far, and
/// the fan of angles below level each is looked down at, from one that
/// ground a step or two down meets, so only a real fall is one.
const OUTLOOKS: u32 = 12;
const OUTLOOK_REACH_WU: f32 = 40.0;
const FALL_RAYS: u32 = 5;
const FALL_LEAST: f32 = 6_f32.to_radians();
const FALL_STEP: f32 = 3_f32.to_radians();

/// How open the land lies about an eye at `eye`, nought on a plain, in a
/// wood or a ravine and one on a cliff's edge, a peak or high in the air:
/// how far below level the view flies free of ground and trees, taken over
/// every bearing, so it is the same whichever way the player faces, comes
/// on as the player nears an edge, and one tree is next to nothing to it.
/// It is whole where half the bearings fall free by `whole`. None where the
/// ground is not all loaded.
fn outlook(eye: Vec3, whole: f32, map: &Map, origin: &RenderOrigin) -> Option<f32> {
    let mut fallen = 0.0;
    for k in 0..OUTLOOKS {
        let flat = Vec2::from_angle(k as f32 * std::f32::consts::TAU / OUTLOOKS as f32);
        for j in 0..FALL_RAYS {
            let down = FALL_LEAST + j as f32 * FALL_STEP;
            let dir = Vec3::new(flat.x * down.cos(), -down.sin(), flat.y * down.cos());
            if meets(eye, dir, OUTLOOK_REACH_WU, true, map, origin).ok()? {
                break;
            }
            fallen += FALL_STEP;
        }
    }
    let share = (2.0 * fallen / OUTLOOKS as f32 / whole).min(1.0);
    Some(share * share * (3.0 - 2.0 * share))
}

/// The rays about the boom that say how far back it has room, and how far
/// apart they are.
const ROOM_RAYS: i32 = 2;
const ROOM_STEP: f32 = 9_f32.to_radians();

/// How far behind an eye at `eye` a boom of `pose` on ground of `tilt` has
/// room among the trees and the rock there, as a share of its full length:
/// what half the rays about it have, so a wood behind keeps the camera out
/// of it and a lone tree does nothing. A plane that falls away behind does
/// not lower the boom here: the lift brings it back over the ground.
fn room(pose: &Pose, eye: Vec3, tilt: Tilt, map: &Map, origin: &RenderOrigin) -> f32 {
    let tilt = if tilt.dot(pose.back()) > 0.0 { tilt } else { Vec2::ZERO };
    let mut clear: Vec<f32> = (-ROOM_RAYS..=ROOM_RAYS)
        .map(|k| {
            let back = Pose { yaw: pose.yaw + k as f32 * ROOM_STEP, reach: 1.0, ..*pose };
            boom_clearance(eye, eye + back.offset(tilt), |at| obstructed(at, map, origin))
        })
        .collect();
    clear.sort_by(f32::total_cmp);
    clear[ROOM_RAYS as usize]
}

/// The majority's mean over a sweep of readings: the readings that agree
/// with most of the sweep on whether there is anything there set it, so
/// one ray crossing a gap does not.
fn majority_mean(readings: &[f32]) -> f32 {
    let some = readings.iter().filter(|&&g| g > 0.0).count();
    let majority_some = 2 * some > readings.len();
    let (sum, n) = readings.iter()
        .filter(|&&g| (g > 0.0) == majority_some)
        .fold((0.0, 0), |(s, n), &g| (s + g, n + 1));
    if n > 0 { sum / n as f32 } else { 0.0 }
}

/// The tiles' standing heights over a player at `player` on rings around the
/// feet, each with the way to it on the ground, in six directions on each.
/// None where a ring is not loaded.
fn heights_about(player: Vec3, rings: [f32; 2], map: &Map, origin: &RenderOrigin) -> Option<Vec<(Vec2, f32)>> {
    rings
        .into_iter()
        .flat_map(|radius| (0..6).map(move |k| Vec2::from_angle(k as f32 * std::f32::consts::TAU / 6.0) * radius))
        .map(|way| {
            let floor = map.stood(origin.tile_at(map, player + Vec3::new(way.x, 0.0, way.y)))?;
            Some((way, seen_y(floor, map) - player.y))
        })
        .collect()
}

/// How steeply the ground rises along `ahead`, the unit way a player faces,
/// as rise to the unit of run: by the plane through their feet nearest to
/// those of `heights`, each with the way to it on the ground, that lie ahead,
/// held to level by `level` of their spread and capped at the steepest tilt.
/// Level where they are all underfoot.
fn rise_ahead(heights: &[(Vec2, f32)], ahead: Vec2, level: f32) -> f32 {
    let (mut xx, mut xy, mut yy, mut rise) = (0.0, 0.0, 0.0, Vec2::ZERO);
    for &(way, height) in heights.iter().filter(|(way, _)| way.dot(ahead) >= 0.0) {
        xx += way.x * way.x;
        xy += way.x * way.y;
        yy += way.y * way.y;
        rise += way * height;
    }
    let hold = level * (xx + yy);
    let (xx, yy) = (xx + hold, yy + hold);
    let area = xx * yy - xy * xy;
    if area <= 0.0 {
        return 0.0;
    }
    (Vec2::new(yy * rise.x - xy * rise.y, xx * rise.y - xy * rise.x) / area).dot(ahead).clamp(-TILT_MAX.tan(), TILT_MAX.tan())
}

/// How wide the ground lies that a player standing at `player` can come to,
/// tile by tile and by no step higher or lower than a jump: nought on a
/// ledge, a ridge or a ravine's floor and one in the open, at a cliff's foot
/// or its edge; and how steeply that ground rises along `ahead`. None where
/// the ground about them is not all loaded.
fn footing(player: Vec3, ahead: Vec2, map: &Map, origin: &RenderOrigin) -> Option<(f32, f32)> {
    let from = map.stood(origin.tile_at(map, player))?;
    let step = (common::grid::JUMP as f32 + 0.5) * common::grid::RISE;
    let mut met = HashSet::from([from]);
    let mut come = vec![(from, seen_y(from, map))];
    let mut next = 0;
    while let Some(&(at, height)) = come.get(next) {
        next += 1;
        for way in qrz::DIRECTIONS {
            let beside = at + way;
            if beside.flat_distance(&from) > FOOTING_TILES {
                continue;
            }
            let floor = map.stood(qrz::Qrz { z: at.z + 1, ..beside })?;
            let there = seen_y(floor, map);
            if (there - height).abs() <= step && met.insert(floor) {
                come.push((floor, there));
            }
        }
    }
    let heights: Vec<(Vec2, f32)> = come.iter().map(|&(tile, height)| ((origin.render_tile(map, tile) - player).xz(), height - player.y)).collect();
    let share = come.len() as f32 / (1 + 3 * FOOTING_TILES * (FOOTING_TILES + 1)) as f32;
    let wide = ((share - FOOTING_NARROW) / (FOOTING_WIDE - FOOTING_NARROW)).clamp(0.0, 1.0);
    Some((wide * wide * (3.0 - 2.0 * wide), rise_ahead(&heights, ahead, FOOTING_LEVEL)))
}

/// How far below level the frame looks for a glider at `feet` whose way
/// falls at `fall`: along it, and lower the higher it is over the land
/// about it, down to ground `ahead` of it, taken over that land's mean so a
/// ledge passed over is little. None where that land is not loaded.
fn glide_down(feet: Vec3, fall: f32, ahead: f32, map: &Map, origin: &RenderOrigin) -> Option<f32> {
    let heights = heights_about(feet, FAR_TILT_RINGS_WU, map, origin)?;
    let over = -heights.iter().map(|(_, height)| height).sum::<f32>() / heights.len() as f32;
    Some((over / ahead).atan().min(GLIDE_DOWN).max(fall))
}

/// How steeply the ground ahead climbs, in radians above the horizontal,
/// read by rays from `eye` across a sweep about `ahead`, the unit
/// ground direction the view looks along: the steepest elevation at which
/// a ray still meets the ground, over the rays that agree with most of
/// them on whether there is ground there. Zero where there is none; None
/// where too little of it is loaded to read. What brings the camera down
/// to look up it.
fn climb_ahead(eye: Vec3, ahead: Vec2, map: &Map, origin: &RenderOrigin) -> Option<f32> {
    let mut grades = Vec::with_capacity((2 * SWEEP_RAYS + 1) as usize);
    for k in -SWEEP_RAYS..=SWEEP_RAYS {
        let flat = Vec2::from_angle(k as f32 * SWEEP_STEP).rotate(ahead);
        // The grade along this ray: the steepest elevation at which a ray
        // still meets the ground within the reach; the lowest ray flying
        // free is no climb.
        let mut grade = None;
        for j in 0..FAN_RAYS {
            let up = OPEN_ELEVATION + j as f32 * FAN_STEP;
            let dir = Vec3::new(flat.x * up.cos(), up.sin(), flat.y * up.cos());
            if !meets(eye, dir, AHEAD_REACH_WU, false, map, origin).ok()? {
                break;
            }
            grade = Some(up);
        }
        grades.push(grade.unwrap_or(0.0));
    }
    Some(majority_mean(&grades))
}

/// The lens `pose` needs to keep the ground ahead in the frame with the
/// player in the lower third: the frame's top ray must clear the climb,
/// `up` above the horizontal, and the pitch the framing fixes puts the top
/// `(1 + drop) · fov / 2` above the camera's sightline down to the player.
fn lens_to_hold(pose: &Pose, tilt: Tilt, up: f32) -> f32 {
    if up <= 0.0 {
        return pose.fov;
    }
    let needed = 2.0 * (pose.down(tilt) + up) / (1.0 + pose.drop);
    needed.clamp(pose.fov, HILL_FOV)
}

/// `pose` raised no further than clears its boom of the ground — the
/// hillside behind a player facing down a slope steeper than the plane
/// follows — its lens and reach untouched. `pose` itself where the boom is
/// already clear, or where not even the lift's highest clears it, since
/// only shortening the boom then can. A wall is never lifted over: the
/// boom is cleared as far as the first one on it, and shortened to that.
fn lifted(pose: Pose, eye: Vec3, tilt: Tilt, map: &Map, origin: &RenderOrigin) -> Pose {
    let top = pose.elevation.max(LIFT_ELEVATION);
    let at = |t: f32| Pose { elevation: pose.elevation.lerp(top, t), ..pose };
    let open = walled(eye, pose.transform(eye, tilt).translation, map, origin);
    first_passing(at, |p| sightline_is_clear(p, eye, tilt, open, map, origin)).unwrap_or(pose)
}

/// The share of the boom from `head`, at the player's eye, back to `foot`
/// that lies short of the first wall its line over the ground meets: a
/// face standing taller than the camera stands over the ground, which no
/// lift is for. One where it meets none. The line is the same at every
/// elevation, so a wall on it is a wall to every lift.
fn walled(head: Vec3, foot: Vec3, map: &Map, origin: &RenderOrigin) -> f32 {
    let mut ground = head.y - EYE_HEIGHT;
    for i in 1..=BOOM_SAMPLES {
        let at = head.lerp(foot, i as f32 / BOOM_SAMPLES as f32);
        let Some((next, _)) = heights_under(Vec3::new(at.x, ground + EYE_HEIGHT, at.z), map, origin) else { return 1.0 };
        if next - ground > STAND_HEIGHT {
            return (i - 1) as f32 / BOOM_SAMPLES as f32;
        }
        ground = next;
    }
    1.0
}

/// The rig's slide `shift` over the shoulder of a player whose eye is at
/// `eye`, as far as it goes clear: beside a wall the rig stays behind
/// the player.
fn slid(shift: Vec3, eye: Vec3, map: &Map, origin: &RenderOrigin) -> Vec3 {
    if shift == Vec3::ZERO {
        return shift;
    }
    shift * boom_clearance(eye, eye + shift, |at| beside(at, |at| grounded(at, BOOM_CLEARANCE, map, origin)))
}

/// Steps of the ladder a lift tries, and the halvings that then bring the
/// first passing step back to the edge it crossed, so the camera is not
/// lifted a whole step past it.
const LADDER_STEPS: u32 = 16;
const EDGE_HALVINGS: u32 = 8;

/// The first pose on `ladder`, from `ladder(0.0)` to `ladder(1.0)`, that
/// passes `test`: the ladder's start where it passes, else the edge it
/// crossed to within the halvings' resolution, found between the ladder's
/// last failing step and its first passing one. None where not even its
/// end passes.
fn first_passing(at: impl Fn(f32) -> Pose, test: impl Fn(&Pose) -> bool) -> Option<Pose> {
    let first = (0..=LADDER_STEPS).find(|&i| test(&at(i as f32 / LADDER_STEPS as f32)))?;
    if first == 0 {
        return Some(at(0.0));
    }
    let (mut open, mut held) = ((first - 1) as f32 / LADDER_STEPS as f32, first as f32 / LADDER_STEPS as f32);
    for _ in 0..EDGE_HALVINGS {
        let mid = (open + held) / 2.0;
        if test(&at(mid)) { held = mid } else { open = mid }
    }
    Some(at(held))
}

/// The yaw `current` turned toward `wanted` over `dt`, as fast as the
/// viewed actor's `turn_pace` steps its heading.
fn turned(current: f32, wanted: f32, turn_pace: f32, dt: f32) -> f32 {
    let diff = angle_diff(current, wanted);
    if diff.abs() > SNAP_THRESHOLD {
        (current + diff * (1.0 - (-following_turn(YAW_EASE, turn_pace) * dt).exp())).rem_euclid(2.0 * PI)
    } else {
        wanted
    }
}

/// Points along the boom at which the ground is read for an obstruction,
/// about a tile apart at its full length so a bump a tile across is not
/// stepped over, and the halvings that then place it to within a hand's
/// width.
const BOOM_SAMPLES: u32 = 24;
const BOOM_HALVINGS: u32 = 6;
/// Clearance kept between the camera and what it would enter, in world
/// units: no less than the near plane, or the ground at the frame's
/// bottom edge is clipped when the boom is shortened onto a slope.
const BOOM_CLEARANCE: f32 = 0.3;
/// How far to each side the camera keeps clear of what it would enter, in
/// world units: past the corners of its near plane at its widest lens, so
/// a face beside it is never cut open.
const CAMERA_WIDTH: f32 = 0.5;

/// The sides a camera is held off the ground to.
const SIDES: [Vec3; 4] = [Vec3::X, Vec3::NEG_X, Vec3::Z, Vec3::NEG_Z];

/// Whether `blocked` holds at `at` or the camera's width to any side.
fn beside(at: Vec3, blocked: impl Fn(Vec3) -> bool) -> bool {
    blocked(at) || SIDES.into_iter().any(|side| blocked(at + side * CAMERA_WIDTH))
}

/// `at`, where a camera would stand clear of the ground under it, moved
/// off whatever ground stands within its width to a side, by as much as
/// that ground stands inside it: so it moves off a face as smoothly as
/// it nears one.
fn held_off(at: Vec3, map: &Map, origin: &RenderOrigin) -> Vec3 {
    SIDES.into_iter().fold(at, |at, side| {
        let clear = boom_clearance(at, at + side * CAMERA_WIDTH, |at| grounded(at, BOOM_CLEARANCE, map, origin));
        at - side * (CAMERA_WIDTH * (1.0 - clear))
    })
}

/// The height above the ground the camera stands at, at least, at the
/// boom's full length: the sightline to the player keeps a clearance over
/// the ground growing from `BOOM_CLEARANCE` at the eye to this, so a bump
/// between them stays under the frame.
const STAND_HEIGHT: f32 = 4.0;

/// How high the tallest thing on the tile at `floor` stands over it, as it
/// is drawn: a tree, a stump or a boulder, nothing where none stands.
fn tallest_on(floor: qrz::Qrz, map: &Map) -> f32 {
    let cover = map.cover_on(floor);
    (0..common::TILE_SLOTS as usize).filter_map(|k| solid_extent(cover, floor.q, floor.r, k)).fold(0.0, |top, (_, height)| top.max(height))
}

/// The height of the ground under `at`, a rendered point, and the height
/// the rock over it begins at. The ground is the tile's a thing at
/// the point's height meets (`Map::stood`), so a point in the rock has
/// the ground that rock is the top of over it. None where it is not
/// loaded.
fn heights_under(at: Vec3, map: &Map, origin: &RenderOrigin) -> Option<(f32, f32)> {
    let floor = map.stood(origin.tile_at(map, at))?;
    Some((surface_y_from(origin.tile(), at.xz(), floor, map), roof_y(origin.tile(), at.xz(), floor, map)))
}

/// Whether `at`, a rendered point, stands within `clearance` of the
/// ground under it or the rock over it.
fn grounded(at: Vec3, clearance: f32, map: &Map, origin: &RenderOrigin) -> bool {
    heights_under(at, map, origin).is_some_and(|(ground, roof)| ground + clearance > at.y || at.y + clearance > roof)
}

/// Whether `at`, a rendered point, stands within the boom's clearance of
/// the ground or the rock over it, or among what stands on its tile.
fn obstructed(at: Vec3, map: &Map, origin: &RenderOrigin) -> bool {
    grounded(at, BOOM_CLEARANCE, map, origin)
        || map.stood(origin.tile_at(map, at)).is_some_and(|floor| surface_y_from(origin.tile(), at.xz(), floor, map) + tallest_on(floor, map) > at.y)
}

/// `at`, a rendered point, raised to the boom's clearance over any water it
/// stands in or under.
fn afloat(at: Vec3, map: &Map, origin: &RenderOrigin) -> Vec3 {
    let water = map.stood(origin.tile_at(map, at)).map_or(f32::NEG_INFINITY, |floor| water_over_y(origin.tile(), at.xz(), floor, map));
    Vec3 { y: at.y.max(water + BOOM_CLEARANCE), ..at }
}

/// Whether `pose`'s sightline to the head of a player whose eye is at `eye`
/// on ground of `tilt` keeps its clearance over the ground along the share
/// `open` of the boom nearest the player, what a lift is asked to clear
/// where a wall stands on the rest. What stands on the ground is not read:
/// the camera is never lifted over a wood.
fn sightline_is_clear(pose: &Pose, eye: Vec3, tilt: Tilt, open: f32, map: &Map, origin: &RenderOrigin) -> bool {
    let (head, foot) = (eye + Vec3::Y * HEAD_OVER_EYE, pose.transform(eye, tilt).translation);
    let rise = (STAND_HEIGHT - BOOM_CLEARANCE) * pose.reach;
    (1..=BOOM_SAMPLES).map(|i| i as f32 / BOOM_SAMPLES as f32).take_while(|&t| t <= open).all(|t| {
        !grounded(head + (foot - head) * t, BOOM_CLEARANCE + rise * t, map, origin)
    })
}

/// The fraction of the boom, from the player's eye to the camera, short
/// of the first point `blocked` holds: 1 when it holds none. Sampled along
/// the boom, then bisected between the last clear point and the first
/// blocked one, so the fraction is continuous as the obstruction moves.
fn boom_clearance(eye: Vec3, camera: Vec3, blocked: impl Fn(Vec3) -> bool) -> f32 {
    let at = |t: f32| eye + (camera - eye) * t;
    let Some(first) = (1..=BOOM_SAMPLES).find(|&i| blocked(at(i as f32 / BOOM_SAMPLES as f32))) else {
        return 1.0;
    };
    let (mut clear, mut held) = ((first - 1) as f32 / BOOM_SAMPLES as f32, first as f32 / BOOM_SAMPLES as f32);
    for _ in 0..BOOM_HALVINGS {
        let mid = (clear + held) / 2.0;
        if blocked(at(mid)) { held = mid } else { clear = mid }
    }
    clear
}

/// The most of the boom, no more than `share` of it, whose end is clear of
/// the rock, `at` giving the point a share along it: `share` itself where
/// that is clear, else short of the rock it ends in.
fn out_of_rock(share: f32, at: impl Fn(f32) -> Vec3, map: &Map, origin: &RenderOrigin) -> f32 {
    let blocked = |t: f32| grounded(at(t), BOOM_CLEARANCE, map, origin);
    if !blocked(share) {
        return share;
    }
    let (mut clear, mut held) = (share, share);
    while clear > 0.0 && blocked(clear) {
        (held, clear) = (clear, (clear - 0.5 / BOOM_SAMPLES as f32).max(0.0));
    }
    for _ in 0..BOOM_HALVINGS {
        let mid = (clear + held) / 2.0;
        if blocked(mid) { held = mid } else { clear = mid }
    }
    clear
}

/// What the land asks of the camera for a player at the middle of a tile,
/// behind one heading stop: the pose, near, or as far toward the far shot
/// as the land lies open and has room behind, and down to hold a climb;
/// the plane it sweeps on; and the climb. Both are of the ground ahead: what
/// falls away behind, a cliff or the ramp the player came up by, would tilt
/// the plane as a climb does, and rock behind is the boom's to clear. On
/// narrow ground both are of that ground alone, since the cliffs beside a
/// ledge are ahead of whoever turns a stop off its line. Under a glider the
/// ground is no plane to sweep on and no climb to look up: the pose looks
/// down.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Land {
    pose: Pose,
    tilt: Tilt,
    climb: f32,
}

impl Land {
    /// The land read for a player whose feet are at `feet`, looking from
    /// behind along `yaw` at a body `tall`, under a glider where it is
    /// `gliding`. None where the ground it reads is not all loaded.
    fn read(feet: Vec3, yaw: f32, tall: f32, gliding: bool, settings: &Settings, map: &Map, origin: &RenderOrigin) -> Option<Land> {
        let eye = feet + Vec3::Y * EYE_HEIGHT;
        let (near, far) = (Pose::near(yaw, tall, settings), Pose::far(yaw, settings));
        let open = outlook(eye, (settings.get(Setting::CameraFall) as f32).to_radians(), map, origin)?;
        let mut pose = near.toward(far, open);
        let (tilt, climb) = if gliding {
            let down = glide_down(feet, glide_fall(settings), settings.get(Setting::CameraGlide) as f32, map, origin)?;
            pose.elevation = pose.elevation.max(down + pose.drop * pose.fov / 2.0);
            (Vec2::ZERO, 0.0)
        } else {
            let rings = [0, 1].map(|i| NEAR_TILT_RINGS_WU[i].lerp(FAR_TILT_RINGS_WU[i], open));
            let ahead = -pose.back();
            let (wide, own) = footing(feet, ahead, map, origin)?;
            // A cliff ahead is no slope: a fall over it is looked down, and
            // up it is the climb's to look
            let rise = own.min(rise_ahead(&heights_about(feet, rings, map, origin)?, ahead, 0.0));
            // From as high as the camera stands: from the player's eye a step
            // already in the frame is a climb
            let stands = eye + Vec3::Y * near.offset(Vec2::ZERO).y;
            (ahead * own.lerp(rise, wide), wide * climb_ahead(stands, ahead, map, origin)?)
        };
        if open > 0.0 {
            pose.reach = pose.reach.min(room(&pose, eye, tilt, map, origin)).max(near.reach);
        }
        let mut pose = pose.toward(pose.hill(climb, tilt), (climb / HILL_GRADE).min(1.0));
        pose.fov = lens_to_hold(&pose, tilt, climb);
        Some(Land { pose, tilt, climb })
    }
}

/// The player the camera follows, as it is drawn this frame.
#[derive(Clone, Copy, Debug)]
struct Player {
    feet: Vec3,
    /// The yaw behind its heading, turned by the glance, and the pace its
    /// heading turns at.
    behind: f32,
    turn_pace: f32,
    /// How tall it stands, its horse under it while it rides.
    tall: f32,
    /// Whether it hangs under a glider.
    gliding: bool,
    /// Whether it is on its way up from a bouncer.
    thrown: bool,
    /// Whether it is locked on a foe.
    locked: bool,
}

impl CameraPose {
    /// Where the camera stands after `dt` for `player` under the glance
    /// `look`. `held` is a pose to stand at whatever the
    /// land says, the close-up's. None where no land has been read yet:
    /// ground still to come leaves the camera as the last that was read
    /// had it.
    fn follow(&mut self, player: Player, look: &mut Look, held: Option<Pose>, settings: &Settings, dt: f32, map: &Map, origin: &RenderOrigin) -> Option<Transform> {
        let Player { feet, behind, turn_pace, tall, gliding, thrown, locked } = player;
        let here = origin.tile_at(map, feet);
        if here.flat_distance(&self.here) > CUT_TILES {
            (self.land, self.read, self.trail) = (None, None, None);
        }
        self.here = here;
        self.pose.yaw = if self.trail.is_none() { behind } else { turned(self.pose.yaw, behind, turn_pace, dt) };
        self.level = ease(self.level, look.held as u8 as f32, GLANCE_EASE, dt);
        let yaw = self.pose.yaw;

        // The land is read for the heading turned to, not the yaw on its
        // way there, so the camera sets off for what the player will see;
        // and from the ground in a jump, or each would open the view
        let here = map.stood(here).map(|floor| qrz::Qrz { z: floor.z + 1, ..floor }).filter(|ground| here.z - ground.z <= HOP_LEVELS).unwrap_or(here);
        let stop = (behind.rem_euclid(2.0 * PI) / ORBIT_STEP).round() as usize % ORBIT_STOPS;
        let asked = (here, stop, map.revision(), tall, gliding, *settings);
        if thrown {
            // On a throw's way up neither the open air about it nor the wall
            // it goes up is where it comes down: drawn off by the one or down
            // to look up the other, the camera would come to the top under
            // the ledge there, and it hides the player. It stays near and sees
            // over the top as the player does
            (self.land, self.read) = (Some(Land { pose: Pose::near(stop as f32 * ORBIT_STEP, tall, settings), tilt: Vec2::ZERO, climb: 0.0 }), None);
        } else if self.read != Some(asked) {
            if let Some(land) = Land::read(origin.render_tile(map, here), stop as f32 * ORBIT_STEP, tall, gliding, settings, map, origin) {
                (self.land, self.read) = (Some(land), Some(asked));
            }
        }
        let land = self.land?;

        let eye = feet + Vec3::Y * EYE_HEIGHT;
        let asks = if locked { land.pose.fight(tall, settings) } else { land.pose };
        let near = Pose::near(yaw, tall, settings);
        let boom_ease = 2.0 / settings.lasts(Setting::CameraLag).as_secs_f32();
        let trail = self.trail.get_or_insert(Trail {
            elevation: Trailing::at(asks.elevation),
            fov: Trailing::at(asks.fov),
            reach: Trailing::at(asks.reach.ln()),
            tilt: [land.tilt.x, land.tilt.y].map(Trailing::at),
            drop: Trailing::at(asks.drop),
            lift: Trailing::at(0.0),
            height: Trailing::at(eye.y),
            clear: Trailing::at(1.0),
        });
        let pose = Pose {
            yaw,
            elevation: trail.elevation.follow(asks.elevation, POSE_EASE, dt),
            fov: trail.fov.follow(asks.fov, POSE_EASE, dt),
            reach: trail.reach.follow(asks.reach.ln(), boom_ease, dt).exp(),
            drop: trail.drop.follow(asks.drop, POSE_EASE, dt),
        };
        let tilt = Vec2::new(trail.tilt[0].follow(land.tilt.x, POSE_EASE, dt), trail.tilt[1].follow(land.tilt.y, POSE_EASE, dt)) * (1.0 - self.level);

        // The look raises or lowers the view from the level pose it is
        // laid over, as far as that allows.
        let pose = pose.toward(Pose { reach: pose.reach, ..near }, self.level);
        let (lowest, highest) = pose.raises();
        look.raise = look.raise.clamp(lowest, highest);
        self.raise = ease(self.raise, look.raise, GLANCE_EASE, dt);
        let mut pose = pose.looked(self.raise);
        pose.elevation += trail.lift.follow(lifted(pose, eye, tilt, map, origin).elevation - pose.elevation, LIFT_EASE, dt);
        let pose = held.unwrap_or(pose);

        let slack = HEIGHT_SLACK * pose.boom();
        let height = trail.height.follow(eye.y, HEIGHT_EASE, dt).clamp(eye.y - slack, eye.y + slack);
        let stand = pose.transform(Vec3 { y: height, ..eye }, tilt);
        // From the boom as it trails, or a new near pose, a horse mounted,
        // would slide the rig at once
        let shift = slid(pose.shift(pose.boom() * trail.clear.at, near.boom().min(pose.boom())), eye, map, origin);
        let head = eye + Vec3::Y * HEAD_OVER_EYE;
        let along = |t: f32| head + shift + (stand.translation - head) * t;
        // Rock that hides the player draws the camera in at its own pace;
        // rock the camera would stand in, at once
        let seen = boom_clearance(along(0.0), along(1.0), |at| grounded(at, 0.0, map, origin));
        let share = trail.clear.follow(seen, if seen < trail.clear.at { HIDDEN_EASE } else { SEEN_EASE }, dt);
        let clear = out_of_rock(share, along, map, origin);
        if clear < share {
            trail.clear = Trailing::at(clear);
        }

        (self.pose, self.tilt, self.climb, self.clearance) = (pose, tilt, land.climb, clear);
        Some(Transform { translation: afloat(held_off(along(clear), map, origin), map, origin), ..stand })
    }
}

pub fn update(
    mut state: ResMut<CameraPose>,
    mut camera: Query<(&mut Projection, &mut Transform), (With<Camera3d>, Without<CloseupCamera>)>,
    actor: Query<(&VisualPosition, &Heading, Option<&Status>, Option<&common_bevy::components::entity_type::EntityType>, Option<&AirTime>, Has<Actor>), (With<crate::components::Viewed>, Without<Camera3d>)>,
    lock: Res<crate::systems::lock::Lock>,
    sea: crate::plugins::water::Sea,
    mut look: ResMut<Look>,
    map: Res<Map>,
    diagnostics: Res<DiagnosticsState>,
    settings: Res<Settings>,
    time: Res<Time>,
    render_origin: Res<RenderOrigin>,
) {
    let Ok((visual, &heading, status, typ, air, own)) = actor.single() else { return };
    let Ok((mut projection, mut c_transform)) = camera.single_mut() else { return };
    // The visual, not the actor's Transform: the same value the actor is
    // drawn at, whichever of the two systems runs first. Everything here is
    // in rendered coordinates; the map is read through the origin.
    // Afloat on the sea the actor rides the swell, and the view with it.
    let feet = visual.current();
    let feet = feet + Vec3::Y * sea.floats(feet, typ, status);
    let player = Player {
        feet,
        behind: (stop_yaw(heading) + look.yaw).rem_euclid(2.0 * PI),
        turn_pace: Status::turn_pace_of(status, &settings),
        tall: crate::systems::combat_ui::height(typ, status).unwrap_or(STANDING_WU),
        gliding: air.is_some_and(|air| air.step == Air::Gliding),
        thrown: air.is_some_and(|air| air.step.thrown()),
        locked: own && lock.foe.is_some(),
    };
    // The close-up holds the boom level with the eye whatever the ground says.
    let held = diagnostics.camera_closeup.then_some(Pose { elevation: 0.0, ..Pose::far(state.pose.yaw, &settings) });
    let Some(stand) = state.follow(player, &mut look, held, &settings, time.delta_secs(), &map, &render_origin) else { return };
    if let Projection::Perspective(p) = &mut *projection {
        p.fov = state.pose.fov;
    }
    *c_transform = stand;
}

#[cfg(test)]
mod tests {
    use super::*;
    use common_bevy::{surface::height_y, systems::movement::surface_y};
    use qrz::{Convert, Qrz};

    const WIDE: f32 = 2.0;

    /// Ground `radius` tiles about the origin, each tile at the level `level`
    /// says with what `cover` says on it.
    fn laid(radius: i32, level: impl Fn(i32, i32) -> i32, cover: impl Fn(i32, i32) -> common::Cover) -> Map {
        use common_bevy::components::entity_type::{decorator::Decorator, EntityType};
        let map = Map::new(qrz::Map::new(common::grid::HEX_RADIUS, common::grid::RISE));
        for q in -radius..=radius {
            for r in -radius..=radius {
                map.insert(Qrz { q, r, z: level(q, r) }, EntityType::Decorator(Decorator { cover: cover(q, r), is_solid: false }));
            }
        }
        map
    }

    fn bare(_: i32, _: i32) -> common::Cover {
        common::Cover::NONE
    }

    fn wood() -> common::Cover {
        (0..common::SITES.len()).fold(common::Cover::NONE, |c, k| c.with(k, common::Content::Pine))
    }

    const FRAME: f32 = 1.0 / 120.0;

    fn on_foot(feet: Vec3, behind: f32) -> Player {
        Player { feet, behind, turn_pace: 1.0, tall: STANDING_WU, gliding: false, thrown: false, locked: false }
    }

    fn near(yaw: f32) -> Pose {
        Pose::near(yaw, STANDING_WU, &Settings::default())
    }

    fn far(yaw: f32) -> Pose {
        Pose::far(yaw, &Settings::default())
    }

    /// The far shot's plane of an even slope, for a player facing north.
    fn sloped(feet: Vec3, map: &Map, origin: &RenderOrigin) -> Option<Tilt> {
        Some(Vec2::NEG_Y * rise_ahead(&heights_about(feet, FAR_TILT_RINGS_WU, map, origin)?, Vec2::NEG_Y, 0.0))
    }

    /// Where the camera stands each frame of a journey: the player's feet
    /// and the yaw behind its heading.
    fn follows(camera: &mut CameraPose, journey: impl Iterator<Item = (Vec3, f32)>, map: &Map) -> Vec<Transform> {
        journey
            .map(|(feet, yaw)| camera.follow(on_foot(feet, yaw), &mut Look::default(), None, &Settings::default(), FRAME, map, &RenderOrigin::default()).expect("loaded"))
            .collect()
    }

    /// `x` and `z` with the height the ground of `map` has there.
    fn on_ground(x: f32, z: f32, map: &Map) -> Vec3 {
        let under: Qrz = map.convert(Vec3::new(x, 0.0, z));
        let (floor, _) = map.get_by_qr(under.q, under.r).expect("loaded");
        Vec3::new(x, surface_y(Vec2::new(x, z), floor, map), z)
    }

    /// Locked on a foe the camera draws back and up, with the player higher
    /// in the frame, over what a foe beside it is hidden by, and comes near
    /// again as the lock goes.
    #[test]
    fn the_camera_stands_over_a_player_locked_on_a_foe() {
        let map = laid(210, |_, _| 0, bare);
        let feet = on_ground(0.0, 0.0, &map);
        let mut camera = CameraPose::default();
        let mut stood = |locked: bool| {
            for _ in 0..(6.0 / FRAME) as usize {
                camera.follow(Player { locked, ..on_foot(feet, 0.0) }, &mut Look::default(), None, &Settings::default(), FRAME, &map, &RenderOrigin::default()).expect("loaded");
            }
            camera.pose
        };
        let (free, locked, freed) = (stood(false), stood(true), stood(false));
        assert!(locked.reach > 1.3 * free.reach && locked.elevation > free.elevation && locked.drop < free.drop, "{locked:?} from {free:?}");
        assert!((freed.reach - free.reach).abs() < 1e-2 && (freed.elevation - free.elevation).abs() < 1e-2);
    }

    /// The camera is near on a plain and backs off at a cliff's edge,
    /// whichever way the player faces there; a tree beside the player is
    /// nothing to it, and in a wood on the edge it stays near.
    #[test]
    fn the_camera_backs_off_where_the_land_falls_away() {
        let origin = RenderOrigin::default();
        let brink = |q: i32, r: i32| if r + q / 2 > 1 { 0 } else { 30 };
        let reach = |map: &Map, yaw: f32| Land::read(map.convert(Qrz { q: 0, r: 0, z: map.get_by_qr(0, 0).unwrap().0.z + 1 }), yaw, STANDING_WU, false, &Settings::default(), map, &origin).expect("loaded").pose.reach;
        let plain = laid(210, |_, _| 0, bare);
        let lone = laid(210, |_, _| 0, |q, r| if (q, r) == (1, 0) { wood() } else { bare(q, r) });
        let (edge, wooded) = (laid(210, brink, bare), laid(210, brink, |_, _| wood()));
        let close = near(0.0).reach;
        for yaw in [0.0, 1.6, PI] {
            assert_eq!(reach(&plain, yaw), close);
            assert_eq!(reach(&lone, yaw), close, "a tree beside the player moves the camera");
            assert!(reach(&edge, yaw) > 2.0 * close, "{} at the edge facing {yaw}", reach(&edge, yaw));
            assert_eq!(reach(&wooded, yaw), close, "backs off into a wood facing {yaw}");
        }
    }

    /// One a bouncer throws up onto a ledge with a wall behind it is in sight
    /// until it is down there: neither the open air it goes up through nor the wall
    /// leaves the camera under the ledge, which would hide the player on it.
    #[test]
    fn a_player_thrown_onto_a_ledge_is_kept_in_sight() {
        use common_bevy::systems::movement::{fall, MOVEMENT_SPEED};
        let (map, origin) = (laid(210, |q, r| match r + q / 2 { ..-12 => 60, -12..-3 => 20, _ => 0 }, bare), RenderOrigin::default());
        let mut camera = CameraPose::default();
        let foot = on_ground(0.0, 0.0, &map);
        for _ in 0..(3.0 / FRAME) as usize {
            camera.follow(on_foot(foot, 0.0), &mut Look::default(), None, &Settings::default(), FRAME, &map, &origin).expect("loaded");
        }
        let near = camera.pose.reach;
        let rises = common::throw::lasts(22.0) as f32;
        let (mut feet, mut ms, mut hidden, mut furthest) = (foot, 0.0f32, 0, 0.0f32);
        // Until it is down on the ledge.
        while ms < rises + 600.0 {
            ms += 1000.0 * FRAME;
            feet.z -= if feet.z < -14.0 { 0.0 } else { MOVEMENT_SPEED * 1000.0 * FRAME };
            let up = foot.y - fall(-rises, ms);
            feet.y = up.max(if ms > rises { on_ground(feet.x, feet.z, &map).y } else { 0.0 });
            let player = Player { thrown: ms < rises, ..on_foot(feet, 0.0) };
            let stand = camera.follow(player, &mut Look::default(), None, &Settings::default(), FRAME, &map, &origin).expect("loaded").translation;
            let head = feet + Vec3::Y * STANDING_WU;
            hidden += (0..=60).any(|k| grounded(head.lerp(stand, k as f32 / 60.0), 0.0, &map, &origin)) as u32;
            furthest = furthest.max(if ms < rises { camera.pose.reach } else { 0.0 });
        }
        assert!(furthest < 1.5 * near, "on its way up it is drawn off to {furthest} from {near}");
        assert_eq!(hidden, 0, "hidden for {} s", hidden as f32 * FRAME);
    }

    /// What falls away behind the player, a cliff or the ramp they came up by,
    /// is nothing to the view, and a cliff ahead turns it down; a hill is
    /// looked up from near by and not from across the island, nor is a step
    /// that the frame holds as it is.
    #[test]
    fn the_view_goes_by_the_ground_ahead() {
        let origin = RenderOrigin::default();
        let looks = |level: &dyn Fn(i32) -> i32, yaw: f32| {
            let map = laid(210, |q, r| level(r + q / 2), bare);
            let land = Land::read(map.convert(Qrz { q: 0, r: 0, z: level(0) + 1 }), yaw, STANDING_WU, false, &Settings::default(), &map, &origin).expect("loaded");
            (land.pose.pitch(land.tilt), land.climb)
        };
        // Each falls to the south, behind a player facing north
        let brink = |south: i32| if south > 1 { 0 } else { 30 };
        let ramp = |south: i32| 30 - south.clamp(0, 7);
        let level = far(0.0).pitch(Vec2::ZERO);
        for (fall, away) in [("a brink", looks(&brink, 0.0).0), ("a ramp", looks(&ramp, 0.0).0)] {
            assert!(away > level - 1e-3, "looks {away} with {fall} behind, {level} on the level");
        }
        let (away, out) = (looks(&brink, 0.0).0, looks(&brink, PI).0);
        assert!(out > away + 0.1, "looks {out} out over a brink, {away} away from it");
        let hill = |off: i32, high: i32| move |south: i32| if south < -off { high } else { 0 };
        assert!(looks(&hill(15, 60), 0.0).0 < 0.0, "a hill near by is looked up");
        assert_eq!(looks(&hill(60, 60), 0.0).1, 0.0, "a hill far off is a climb");
        assert_eq!(looks(&hill(15, 5), 0.0).1, 0.0, "a step already in the frame is a climb");
    }

    /// On a ledge between a wall and a drop the frame holds as the player
    /// turns to either side of its line, and tilts with the ledge where that
    /// climbs; at the foot of the same wall on open ground it looks up it.
    #[test]
    fn a_ledge_is_looked_along_and_a_wall_looked_up() {
        let origin = RenderOrigin::default();
        let read = |map: &Map, stops: i32| {
            let feet = map.convert(Qrz { q: 0, r: 0, z: map.get_by_qr(0, 0).unwrap().0.z + 1 });
            Land::read(feet, (stops as f32 * ORBIT_STEP).rem_euclid(2.0 * PI), STANDING_WU, false, &Settings::default(), map, &origin).expect("loaded")
        };
        let beside = |q: i32, drop: i32| if q < -1 { 40 } else if q > 1 { -drop } else { 0 };
        let ledge = laid(210, |q, _| 60 + beside(q, 40), bare);
        let looks = [-3, -2, -1, 0, 1, 2, 3].map(|stops| { let land = read(&ledge, stops); land.pose.pitch(land.tilt) });
        assert!(looks.iter().all(|look| *look > 0.0 && (look - looks[3]).abs() < 1e-3), "{looks:?}");
        let climbing = laid(210, |q, r| 60 - (r + q / 2).div_euclid(3) + beside(q, 40), bare);
        let tilt = read(&climbing, 0).tilt;
        assert!(tilt.y < -0.1 && tilt.x.abs() < 0.1, "climbs toward -z: {tilt:?}");
        let foot = read(&laid(210, |q, _| 60 + beside(q, 0), bare), 1);
        assert!(foot.climb > 0.0 && foot.pose.pitch(foot.tilt) < 0.0, "{foot:?}");
    }

    /// Gliding toward a mountain the camera looks down, at least as steeply
    /// as the glide falls, where on foot it looks up the climb; and lower
    /// the higher the glider is over the land.
    #[test]
    fn a_glide_looks_down_the_way_it_falls() {
        let origin = RenderOrigin::default();
        let mountain = laid(210, |q, r| (-(r + q / 2) - 12).max(0) * 2, bare);
        let fall = glide_fall(&Settings::default());
        assert!(fall > 0.0);
        let down = |height: f32, gliding: bool| {
            let player = Player { gliding, ..on_foot(on_ground(0.0, 0.0, &mountain) + Vec3::Y * height, 0.0) };
            let stand = CameraPose::default().follow(player, &mut Look::default(), None, &Settings::default(), FRAME, &mountain, &origin).expect("loaded");
            -stand.forward().y.asin()
        };
        assert!(down(0.0, false) < 0.0, "on foot the camera looks up the mountain: {}", down(0.0, false));
        let falls = [0.0, 10.0, 30.0, 60.0, 90.0].map(|height| down(height, true));
        assert!(falls.iter().all(|&down| down >= fall - 1e-4), "{falls:?} for a fall of {fall}");
        assert!(falls[4] > falls[3] && falls[3] > falls[1], "no lower from higher: {falls:?}");
    }

    /// A setting changed while the player stands moves the camera there, and
    /// no faster than it trails anything else.
    #[test]
    fn the_camera_heeds_its_settings_as_they_change() {
        let origin = RenderOrigin::default();
        let plain = laid(210, |_, _| 0, bare);
        let player = on_foot(on_ground(0.0, 0.0, &plain), 0.0);
        let (mut camera, mut settings) = (CameraPose::default(), Settings::default());
        let mut stand = |settings: &Settings, frames: u32| {
            (0..frames).map(|_| camera.follow(player, &mut Look::default(), None, settings, FRAME, &plain, &origin).expect("loaded").translation).last().expect("a frame")
        };
        let before = stand(&settings, 1);
        settings.set(Setting::CameraNear, 2 * settings.get(Setting::CameraNear));
        assert!(stand(&settings, 1).distance(before) < 0.1, "thrown there");
        let after = stand(&settings, 2400);
        assert!((after.z - before.z - near(0.0).boom()).abs() < 0.1, "from {before} to {after}");
    }

    /// A player's jump is the player's in the frame: the camera rises by
    /// well under what they do. However the ground steps under them it
    /// takes no step of its own, and once they stand it is still.
    #[test]
    fn the_camera_trails_the_player() {
        let stairs = laid(210, |q, r| (r + q / 2).div_euclid(3) * 2, bare);
        let mut camera = CameraPose::default();
        let speed = 7.5 * FRAME;
        let walk: Vec<Vec3> = (0..1200).map(|i| on_ground(0.0, -30.0 + i as f32 * speed, &stairs)).collect();
        let stands = follows(&mut camera, walk.iter().map(|&feet| (feet, 0.0)), &stairs);
        let steps = |heights: &[f32]| heights.windows(3).map(|w| (w[2] - 2.0 * w[1] + w[0]).abs()).fold(0.0, f32::max);
        let (player, view) = (steps(&walk.iter().map(|at| at.y).collect::<Vec<_>>()), steps(&stands.iter().map(|at| at.translation.y).collect::<Vec<_>>()));
        assert!(player > 1.0 && view < 0.2 * player, "the player steps {player}, the camera {view}");

        let last = *walk.last().unwrap();
        let stood = follows(&mut camera, std::iter::repeat_n((last, 0.0), 1800), &stairs);
        let moved = stood[1700].translation.distance(stood[1799].translation);
        assert!(moved < 1e-3, "a standing player's camera moves {moved}");

        let plain = laid(210, |_, _| 0, bare);
        let feet = on_ground(0.0, 0.0, &plain);
        let mut camera = CameraPose::default();
        let from = follows(&mut camera, std::iter::once((feet, 0.0)), &plain)[0].translation.y;
        let leap = (0..60).map(|i| (feet + Vec3::Y * (3.0 * (PI * i as f32 / 60.0).sin()), 0.0));
        let rose = follows(&mut camera, leap, &plain).iter().map(|at| at.translation.y - from).fold(0.0, f32::max);
        assert!(rose > 0.0 && rose < 0.7 * 3.0, "rises {rose} for a jump of 3");
    }

    /// Rising ground ahead opens the lens until the frame's top clears
    /// its sightline; level or falling ground leaves the lens alone.
    #[test]
    fn the_lens_opens_to_hold_a_rise_in_the_frame() {
        let rest = near(0.0);
        let up = 20_f32.to_radians();
        let fov = lens_to_hold(&rest, Vec2::ZERO, up);
        assert!(fov > rest.fov && fov <= HILL_FOV, "{fov}");
        let held = Pose { fov, ..rest };
        let top = held.pitch(Vec2::ZERO) - held.fov / 2.0;
        assert!(top <= -up + 1e-4 || fov == HILL_FOV, "top {top} above the slope's sightline {}", -up);
        assert_eq!(lens_to_hold(&rest, Vec2::ZERO, 0.0), rest.fov);
    }

    /// A ray from the eye over flat ground flies free; one cast at a wall
    /// of tiles meets it, and the sensor reads the wall as a climb.
    #[test]
    fn rays_meet_a_wall_and_fly_free_over_a_plain() {
        use common_bevy::components::entity_type::{decorator::Decorator, EntityType};
        let map = Map::new(qrz::Map::new(1.0, 0.8));
        let ground = EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false });
        for q in -220..=220 {
            for r in -220..=220 {
                // A wall of 80 levels across the north (negative z) half, some tiles out.
                let wall = r < -12;
                map.insert(Qrz { q, r, z: if wall { 80 } else { 0 } }, ground);
            }
        }
        let eye = map.convert(Qrz { q: 0, r: 0, z: 1 }) + Vec3::Y * EYE_HEIGHT;
        let plain = climb_ahead(eye, Heading::from_degrees(180.0).to_world_dir(), &map, &RenderOrigin::default()).expect("loaded");
        assert_eq!(plain, 0.0);
        let wall = climb_ahead(eye, Heading::NORTH.to_world_dir(), &map, &RenderOrigin::default()).expect("loaded");
        assert!(wall > 0.0, "climb {wall}");
    }

    /// On a slope the plane the camera sweeps on tilts with the ground, so
    /// the camera stands lower behind a player facing up it and higher
    /// behind one facing down it; on the level it is neither.
    #[test]
    fn the_sweep_plane_tilts_with_the_ground() {
        use common_bevy::components::entity_type::{decorator::Decorator, EntityType};
        let map = Map::new(qrz::Map::new(1.0, 0.8));
        let ground = EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false });
        for q in -60..=60 {
            for r in -60..=60 {
                // A slope rising one level per tile toward -z.
                map.insert(Qrz { q, r, z: -(r + q / 2) }, ground);
            }
        }
        let feet = map.convert(Qrz { q: 0, r: 0, z: 1 });
        let tilt = sloped(feet, &map, &RenderOrigin::default()).expect("loaded");
        assert!(tilt.y < -0.2 && tilt.x.abs() < 0.1, "rises toward -z: {tilt:?}");
        let rest = near(0.0);
        let facing_up = Pose { yaw: 0.0, ..rest };
        let facing_down = Pose { yaw: std::f32::consts::PI, ..rest };
        assert!(facing_up.offset(tilt).y < rest.offset(Vec2::ZERO).y, "camera behind a climber stands low");
        assert!(facing_down.offset(tilt).y > rest.offset(Vec2::ZERO).y, "camera behind a descender stands high");
        let reach = |p: &Pose| p.offset(tilt).length();
        assert!(reach(&facing_up) < reach(&facing_down), "an ellipse: nearer looking up, farther looking down");
        assert!(facing_up.pitch(tilt) < facing_down.pitch(tilt), "the frame looks up the slope, then down it");
    }

    /// A climb ahead brings the hill pose down until its crest stands its
    /// rise above the frame's centre, under the top: a steeper climb, a
    /// lower pose, never above the ceiling and never below the eye, the
    /// boom at its full length and the lens opening for what the elevation
    /// cannot reach; and on a slope the plane has already brought the
    /// camera down, so the same climb asks less.
    #[test]
    fn the_hill_pose_holds_the_climb() {
        let mut last = far(0.0).elevation;
        for up in [5, 15, 25, 30] {
            let up = (up as f32).to_radians();
            let hill = far(0.0).hill(up, Vec2::ZERO);
            assert!(hill.elevation <= last && hill.elevation >= 0.0, "{} for a climb of {up}", hill.elevation);
            assert_eq!(hill.boom(), CAMERA_DISTANCE);
            let above_centre = hill.pitch(Vec2::ZERO) + up;
            let placed = (above_centre - CREST_RISE * hill.fov / 2.0).abs() < 1e-4 && above_centre < hill.fov / 2.0;
            let fov = lens_to_hold(&hill, Vec2::ZERO, up);
            let held = Pose { fov, ..hill };
            let top = held.pitch(Vec2::ZERO) - held.fov / 2.0;
            assert!(placed || top <= -up + 1e-4, "crest {above_centre} above the centre, top {top}, for a climb of {up}");
            last = hill.elevation;
        }
        let up = 25_f32.to_radians();
        let rising_ahead = Vec2::new(0.0, -0.4);
        assert!(far(0.0).hill(up, rising_ahead).elevation > far(0.0).hill(up, Vec2::ZERO).elevation, "the plane does part of the work");
    }

    /// Afloat on a lake and looking up, the camera comes down to the eye and
    /// would stand in the water: it stands its clearance over the surface,
    /// under a roof the lake runs on under as in the open.
    #[test]
    fn the_camera_never_stands_in_water() {
        let origin = RenderOrigin::default();
        for roofed in [false, true] {
            use common_bevy::components::entity_type::{decorator::Decorator, EntityType};
            let map = laid(210, |_, _| if roofed { 60 } else { 0 }, bare);
            for q in -210..=210 {
                for r in -210..=210 {
                    if roofed {
                        map.insert_under(q, r, common::grid::Floor { ground: 0.into(), roof: 57.into(), water: None }, EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false }));
                    }
                    map.set_water(Qrz { q, r, z: 0 }, Some(8));
                }
            }
            let (surface, draft) = (height_y(7.5), 1.5);
            let feet = Vec3::Y * (surface - draft);
            let (mut camera, mut look) = (CameraPose::default(), Look { held: true, yaw: 0.0, raise: 1.0 });
            for frame in 0..600 {
                let stand = camera.follow(on_foot(feet, frame as f32 * FRAME), &mut look, None, &Settings::default(), FRAME, &map, &origin).expect("loaded").translation;
                assert!(stand.y >= surface + BOOM_CLEARANCE - 1e-3, "frame {frame}: at {} over water at {surface}, roofed {roofed}", stand.y);
            }
            assert!(camera.pose.elevation < 0.1, "the look came down to the eye: {:?}", camera.pose);
        }
    }

    /// Facing down ground that rises behind the player more steeply than
    /// the plane follows, the hillside stands on the open pose's boom: the
    /// camera is lifted over it, its boom at its full length and its lens
    /// untouched, until it stands its height over the ground and no higher.
    #[test]
    fn a_hillside_behind_angles_the_camera_up() {
        // Two levels a tile toward +z, behind a player facing north, all of it
        // over the sea.
        let map = laid(60, |q, r| 200 + 2 * (r + q / 2), bare);
        let feet = map.convert(Qrz { q: 0, r: 0, z: 201 });
        let eye = feet + Vec3::Y * EYE_HEIGHT;
        let tilt = sloped(feet, &map, &RenderOrigin::default()).expect("loaded");
        let clear = |p: &Pose| sightline_is_clear(p, eye, tilt, 1.0, &map, &RenderOrigin::default());
        let open = far(0.0);
        assert!(!clear(&open), "the hillside stands on the open pose's boom");
        let up = lifted(open, eye, tilt, &map, &RenderOrigin::default());
        assert!(clear(&up) && up.elevation > open.elevation, "{up:?}");
        assert!(up.fov == open.fov && up.boom() == CAMERA_DISTANCE, "{up:?}");
        let camera = up.transform(eye, tilt).translation;
        let under: Qrz = map.convert(camera);
        let (floor, _) = map.get_by_qr(under.q, under.r).expect("loaded");
        let height = camera.y - surface_y(camera.xz(), floor, &map);
        assert!(height >= STAND_HEIGHT - 1e-3, "stands {height} over the ground");
        let lower = Pose { elevation: up.elevation - 1_f32.to_radians(), ..up };
        assert!(!clear(&lower), "lifted past the edge: {up:?}");
        assert_eq!(lifted(up, eye, tilt, &map, &RenderOrigin::default()), up, "a clear boom is left alone");
    }

    /// The camera reads the ground through the origin's tile, so the same
    /// hillside at the world's origin and millions of tiles out gives the
    /// same tilt, footing, climb, outlook, lift and clearance, bit for bit.
    #[test]
    fn the_camera_reads_the_ground_the_same_however_far_out() {
        use common_bevy::components::entity_type::{decorator::Decorator, EntityType};
        let read = |at: Qrz| {
            let map = Map::new(qrz::Map::new(1.0, 0.8));
            let ground = EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false });
            for q in -60..=60 {
                for r in -60..=60 {
                    map.insert(Qrz { q: at.q + q, r: at.r + r, z: 2 * (r + q / 2) }, ground);
                }
            }
            let mut origin = RenderOrigin::default();
            origin.rebase(&map, at);
            let feet = origin.render_tile(&map, Qrz { z: 1, ..at });
            let eye = feet + Vec3::Y * EYE_HEIGHT;
            let tilt = sloped(feet, &map, &origin).expect("loaded");
            let climb = climb_ahead(eye, Heading::NORTH.to_world_dir(), &map, &origin);
            let open = outlook(eye, 0.2, &map, &origin);
            let up = lifted(far(0.0), eye, tilt, &map, &origin);
            let clear = boom_clearance(eye, up.transform(eye, tilt).translation, |at| obstructed(at, &map, &origin));
            (tilt, footing(feet, Vec2::NEG_Y, &map, &origin).expect("loaded"), climb, open, up, clear)
        };
        assert_eq!(read(Qrz { q: 0, r: 0, z: 0 }), read(Qrz { q: -1_600_000, r: 2_400_000, z: 0 }));
    }

    /// A stand the pose asks for is one the boom allows: on level ground
    /// nothing obstructs the boom at the lowest pose, level with the eye,
    /// so the camera stands where the pose put it, not pulled up the boom
    /// toward the head.
    #[test]
    fn the_lowest_stand_is_clear_on_level_ground() {
        use common_bevy::components::entity_type::{decorator::Decorator, EntityType};
        let map = Map::new(qrz::Map::new(1.0, 0.8));
        let ground = EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false });
        for q in -30..=30 {
            for r in -30..=30 {
                map.insert(Qrz { q, r, z: 0 }, ground);
            }
        }
        let feet = map.convert(Qrz { q: 0, r: 0, z: 1 });
        let eye = feet + Vec3::Y * EYE_HEIGHT;
        for yaw in [0.0, 1.0, 2.5] {
            let low = Pose { elevation: 0.0, ..far(yaw) };
            let clear = boom_clearance(eye, low.transform(eye, Vec2::ZERO).translation, |at| obstructed(at, &map, &RenderOrigin::default()));
            assert_eq!(clear, 1.0, "the boom at yaw {yaw} is obstructed at {clear}");
        }
    }

    /// A wood behind a player leaves the boom room short of it, and is never
    /// lifted over; a lone tree there takes no room at all.
    #[test]
    fn a_wood_behind_leaves_less_room_and_a_tree_does_not() {
        let origin = RenderOrigin::default();
        let behind = |q: i32, r: i32| Map::new(qrz::Map::new(1.0, 0.8)).convert(Qrz { q, r, z: 0 });
        let banked = laid(40, |_, _| 0, |q, r| if (15.0..25.0).contains(&behind(q, r).z) { wood() } else { common::Cover::NONE });
        let lone = laid(40, |_, _| 0, |q, r| if (q, r) == (0, 5) { wood() } else { common::Cover::NONE });
        let eye = banked.convert(Qrz { q: 0, r: 0, z: 1 }) + Vec3::Y * EYE_HEIGHT;
        let open = far(0.0);
        assert_eq!(lifted(open, eye, Vec2::ZERO, &banked, &origin), open, "lifted over a wood");
        let short = room(&open, eye, Vec2::ZERO, &banked, &origin);
        assert!(short > 0.0 && short * CAMERA_DISTANCE < 17.0, "room {short} before a wood");
        assert!(obstructed(eye + open.offset(Vec2::ZERO) * (9.0 / CAMERA_DISTANCE), &lone, &origin), "the lone tree stands on the boom");
        assert_eq!(room(&open, eye, Vec2::ZERO, &lone, &origin), 1.0);
    }

    /// The view behind each heading looks along it, so the sensor reads
    /// the ground ahead of the player while the look is nothing.
    #[test]
    fn the_view_looks_along_the_heading_and_the_look_turns_it() {
        for slot in 0..ORBIT_STOPS as u8 {
            let heading = Heading::from_slot(slot);
            let ahead = -far(stop_yaw(heading)).back();
            assert!((ahead - heading.to_world_dir()).length() < 1e-5, "slot {slot}: {ahead:?}");
        }
        let behind = Look { held: true, yaw: PI, raise: 0.0 };
        let wrapped = behind.moved(-Vec2::X, 0.1);
        assert!(wrapped.yaw.abs() <= PI, "within half a turn: {wrapped:?}");
        assert!(Look::default().moved(Vec2::ZERO, 0.1).held && !Look::default().held, "held with no arrow down");
    }

    /// Looking up lowers the camera to the eye and then turns the frame up
    /// past it, the player kept in the frame; looking down raises it
    /// toward overhead. The frame's top climbs the whole way up.
    #[test]
    fn a_raised_look_turns_the_frame_up_to_the_sky() {
        for base in [far(0.3), near(0.3)] {
            let (lowest, highest) = base.raises();
            assert!(lowest < 0.0 && highest > 0.0, "{base:?}");
            let top = |p: &Pose| p.fov / 2.0 - p.pitch(Vec2::ZERO);
            let mut last = f32::MIN;
            for i in 0..=40 {
                let raise = lowest + (highest - lowest) * i as f32 / 40.0;
                let looked = base.looked(raise);
                assert!(looked.elevation >= 0.0 && looked.drop < 1.0, "{looked:?}");
                assert!(top(&looked) >= last - 1e-5, "the top fell at {raise}: {looked:?}");
                last = top(&looked);
            }
            assert!((base.looked(lowest).elevation - LOOK_OVERHEAD.max(base.elevation)).abs() < 1e-5, "overhead: {:?}", base.looked(lowest));
            assert!(top(&base.looked(highest)) > 45_f32.to_radians(), "the sky: {:?}", base.looked(highest));
            assert_eq!(base.looked(0.0), base);
        }
    }

    /// Where the player's eye lands in the frame, as fractions of the
    /// half-width and half-height, right and up positive.
    fn eye_in_frame(pose: &Pose, tilt: Tilt) -> Vec2 {
        let eye = Vec3::new(3.0, 20.0, -7.0);
        let mut camera = pose.transform(eye, tilt);
        camera.translation += pose.shift(pose.boom(), near(0.0).boom());
        let p = camera.compute_affine().inverse().transform_point3(eye);
        let half_v = (pose.fov / 2.0).tan();
        Vec2::new(p.x / -p.z / (half_v * WIDE), p.y / -p.z / half_v)
    }

    /// The slide over the shoulder follows the reach the camera has: none at
    /// the near pose's boom and past it, more the shorter rock draws it.
    #[test]
    fn the_shoulder_follows_the_reach() {
        let pose = near(0.4);
        assert_eq!((pose.shift(pose.boom(), near(0.0).boom()).length(), pose.shift(CAMERA_DISTANCE, pose.boom()).length()), (0.0, 0.0));
        let (near, far) = (pose.shift(2.0, pose.boom()).length(), pose.shift(8.0, pose.boom()).length());
        assert!(near > far && far > 0.0, "{near} at 2, {far} at 8");
    }

    /// The shoulder moves the player across the frame, not down it: at
    /// full boom the eye is on the frame's centre line, a third of the way
    /// down; drawn in, it is left of it, at the same height.
    #[test]
    fn the_shoulder_moves_the_player_across_the_frame() {
        let level = Pose { elevation: 0.0, ..near(1.1) };
        let at_full = eye_in_frame(&level, Vec2::ZERO);
        assert!(at_full.x.abs() < 1e-4 && (at_full.y + PLAYER_DROP).abs() < 0.02, "{at_full:?}");
        let drawn_in = eye_in_frame(&Pose { reach: 0.25 * level.reach, ..level }, Vec2::ZERO);
        assert!(drawn_in.x < -0.1, "left of centre: {drawn_in:?}");
        assert!((drawn_in.y - at_full.y).abs() < 0.02, "same height: {drawn_in:?} vs {at_full:?}");
    }

    /// A wall behind the player is never lifted over: walking away from
    /// its foot the boom is let out as the player goes, the camera never
    /// thrown from one frame to the next.
    #[test]
    fn a_wall_behind_lets_the_boom_out_as_the_player_leaves_it() {
        let map = laid(210, |q, r| if r + q / 2 <= -30 { 30 } else { 0 }, bare);
        let foot = map.convert(Qrz { q: 0, r: 0, z: 1 }) + Vec3::new(0.3, 0.0, -49.0);
        let step = 7.5 * FRAME;
        let mut camera = CameraPose::default();
        let off: Vec<Vec3> = (0..780).map(|i| {
            let feet = foot + Vec3::Z * (i as f32 * step);
            let stand = follows(&mut camera, std::iter::once((feet, PI)), &map)[0];
            assert!(camera.pose.elevation <= near(0.0).elevation + 1e-2, "lifted over the wall: {:?}", camera.pose);
            stand.translation - feet
        }).collect();
        // The first frame places the camera, the shoulder with the next
        let most = off.windows(2).skip(1).map(|w| w[1].distance(w[0])).fold(0.0, f32::max);
        let out = |at: Vec3| at.xz().length();
        assert!(out(off[0]) < 3.0 && out(off[779]) > 0.9 * near(0.0).boom(), "from {} to {}", out(off[0]), out(off[779]));
        assert!(most < 3.0 * step, "thrown {most} in a frame of {step}");
    }

    /// Between two walls, whichever way it is turned, the camera stands its
    /// width clear of both: no corner of its near plane is in the rock.
    #[test]
    fn between_walls_the_camera_stands_clear() {
        let map = laid(210, |q, _| if q.abs() <= 1 { 0 } else { 20 }, bare);
        let in_rock = |at: Vec3| heights_under(at, &map, &RenderOrigin::default()).is_some_and(|(ground, _)| at.y < ground);
        for side in [0.0, 0.9, -0.9] {
            let feet = map.convert(Qrz { q: 0, r: 0, z: 1 }) + Vec3::X * side;
            let mut camera = CameraPose::default();
            for frame in 0..960 {
                let yaw = (frame as f32 / 960.0 * 2.0 * PI).rem_euclid(2.0 * PI);
                let stand = follows(&mut camera, std::iter::once((feet, yaw)), &map)[0];
                let (near, half) = (0.25, 0.25 * (camera.pose.fov / 2.0).tan());
                for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                    let corner = stand.translation + stand.forward() * near + stand.right() * (x * half * WIDE) + stand.up() * (y * half);
                    assert!(!in_rock(corner), "yaw {yaw}, {side} off the middle: a corner of the frame is in the rock");
                }
            }
        }
    }
}
