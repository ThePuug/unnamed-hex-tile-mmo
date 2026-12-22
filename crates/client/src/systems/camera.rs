//! The gameplay camera: a pose behind the player that follows the heading,
//! opens toward the ceiling over open ground, and comes down to look up a
//! climb. Only a glance moves it: the [`Look`] laid over the level pose
//! while the look key is held, gone when it is let go.
//!
//! The pose is where the player stands and nothing else: every tile has
//! an ideal pose behind each heading ([`Ideals`]), read off the ground
//! from its centre, and the camera stands between the ideals of the three
//! tiles round the player by how near each centre is. So it moves as the
//! player moves and is still while the player is. Only what a key does
//! without moving the player goes by the clock: the turn and the glance.

use bevy::{core_pipeline::prepass::DepthPrepass, pbr::{DistanceFog, FogFalloff}, prelude::*};
use crate::plugins::water::SEA_LEVEL_Y;
use crate::resources::RenderOrigin;
use crate::systems::{closeup::CloseupCamera, ease, following_turn};
use std::f32::consts::PI;

use bevy::render::view::{ColorGrading, ColorGradingGlobal};
use crate::plugins::{diagnostics::DiagnosticsState, ink::Ink, vignette::VignetteSettings};
use common_bevy::{
    components::{heading::{Heading, HEADING_SLOTS}, position::VisualPosition, status::Status, *},
    resources::map::Map,
    systems::movement::{roof_y_under, solid_extent, standing_y, surface_y_from, water_y_under},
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

/// Vertical field of view at rest: a narrow telephoto.
const REST_FOV: f32 = 15_f32.to_radians();
/// The ceiling's lens and the elevation of its boom: low and moderate, so
/// that with the player in the lower third the frame looks out across the
/// ground to the haze, with the horizon in its upper part and sky above.
const CEILING_FOV: f32 = 35_f32.to_radians();
const CEILING_ELEVATION: f32 = 12_f32.to_radians();
/// The highest the boom is lifted to clear what stands on it.
const LIFT_ELEVATION: f32 = 55_f32.to_radians();
/// How far below the frame's centre the player stands, as a fraction of
/// the half-height: the look point is that much ahead on the ground. And
/// how far above it the crest of a climb stands, the same, so the frame
/// points up the climb with sky over it.
const PLAYER_DROP: f32 = 1.0 / 3.0;
const CREST_RISE: f32 = 1.0 / 3.0;
/// The widest the lens opens to hold rising ground in the frame, and the
/// rise ahead at which the frame has fully committed to the pose that
/// holds it.
const HILL_FOV: f32 = 60_f32.to_radians();
const HILL_GRADE: f32 = 25_f32.to_radians();
/// The plane the camera sweeps on is the ground's under the player: the
/// steepest it is allowed to tilt, short of the angle of repose so a brink
/// does not flip it.
const TILT_MAX: f32 = 30_f32.to_radians();
/// As the boom draws in, by the pose's reach or to an obstruction, the rig
/// slides this far over the player's right shoulder so the player does
/// not fill the frame.
const SHOULDER_WU: f32 = 1.2;
/// Among trees the camera closes in: the rest pose's elevation on a boom
/// this share of its length, with this lens, so the frame still looks down
/// on the player from over the shoulder and never up past the horizon. A
/// tile's ideal closes in by the share of the tiles about it that stand
/// among trees, so one gap in a wood does not pump the boom. That share
/// is also the nearest a prop on the boom draws the camera in.
const CLOSE_REACH: f32 = 0.075;
const CLOSE_FOV: f32 = 40_f32.to_radians();
/// The glance: how fast the held look keys turn and raise the view, in
/// radians a second; the highest a lowered look stands the camera over the
/// player; and, raised past the eye, the further rise over which the lens
/// opens to the hill's and the player sinks toward the frame's bottom edge.
const LOOK_TURN_RATE: f32 = 120_f32.to_radians();
const LOOK_RAISE_RATE: f32 = 60_f32.to_radians();
const LOOK_OVERHEAD: f32 = 70_f32.to_radians();
const LOOK_SKY: f32 = 20_f32.to_radians();
const LOOK_DROP: f32 = 0.85;
/// Ground distances around the player at which the plane is fitted, in
/// world units, in each of six directions; and, closed in among trees,
/// two and three tiles out, since a boom that short stands on the ground
/// at the player's feet and not on the hillside around it.
const TILT_RINGS_WU: [f32; 2] = [20.0, 45.0];
const CLOSE_TILT_RINGS_WU: [f32; 2] = [2.0 * TILE_ACROSS_WU, 3.0 * TILE_ACROSS_WU];
/// A tile's width flat to flat.
const TILE_ACROSS_WU: f32 = 1.732_050_8 * common::grid::HEX_RADIUS;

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

/// The ground's plane under the player as a gradient: its rise per unit
/// of run in world x and z. Zero is level.
pub type Tilt = Vec2;

impl Pose {
    /// The widest pose: the frame's top ray above the horizontal.
    fn ceiling(yaw: f32) -> Self {
        Pose { yaw, elevation: CEILING_ELEVATION, fov: CEILING_FOV, reach: 1.0, drop: PLAYER_DROP }
    }

    /// The pose from the height the ladder and the streamed tiles are
    /// measured by, the lens narrow: the elevation the close pose keeps.
    fn rest(yaw: f32) -> Self {
        Pose { yaw, elevation: (camera_height(MAX_GAMEPLAY_FOV) / CAMERA_DISTANCE).atan(), fov: REST_FOV, reach: 1.0, drop: PLAYER_DROP }
    }

    /// The pose among trees: rest's elevation, over the shoulder on a
    /// short boom.
    fn close(yaw: f32) -> Self {
        Pose { yaw, fov: CLOSE_FOV, reach: CLOSE_REACH, ..Pose::rest(yaw) }
    }

    /// The pose that holds a climb of `up` ahead: the ceiling's lens, and
    /// the elevation that puts the crest its rise above the frame's centre
    /// on ground of `tilt` — no higher than the ceiling's and never below
    /// the eye, the lens opening for what the elevation cannot reach. On a
    /// slope the plane has already brought the camera down, so the same
    /// climb asks less.
    fn hill(yaw: f32, up: f32, tilt: Tilt) -> Self {
        let open = Pose::ceiling(yaw);
        let crest = (open.drop + CREST_RISE) * open.fov / 2.0;
        let elevation = ((crest - up).tan() - tilt.dot(open.back())).atan().clamp(0.0, open.elevation);
        Pose { elevation, ..open }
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
    /// `reach` back on the ground: nothing at the boom's full length,
    /// growing as it draws in, whether the pose drew it in or an
    /// obstruction did.
    fn shift(&self, reach: f32) -> Vec3 {
        let back = self.back();
        Vec3::new(back.y, 0.0, -back.x) * (SHOULDER_WU * (1.0 - reach / CAMERA_DISTANCE))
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

/// The camera as it stands: the pose it is at, and what of the ground put
/// it there, each as the ideals round the player blend it. Between frames
/// it keeps only what goes by the clock: the yaw's turn in `pose`, and
/// the glance.
#[derive(Resource)]
pub struct CameraPose {
    pub pose: Pose,
    /// How steeply the ground ahead climbs, in radians.
    pub climb: f32,
    /// The ground's plane under the player: what the camera sweeps on.
    pub tilt: Tilt,
    /// The fraction of the boom the camera stands at.
    pub clearance: f32,
    /// How far the glance is laid over the pose, none to whole, and how
    /// far it is raised, each eased after the held look.
    level: f32,
    raise: f32,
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
/// the ceiling on a level plane, whatever the ground, so a look reaches as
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
    commands.insert_resource(CameraPose { pose: Pose::rest(0.0), climb: 0.0, tilt: Vec2::ZERO, clearance: 1.0, level: 0.0, raise: 0.0 });
    commands.insert_resource(ClearColor(HAZE_COLOR));

    commands.spawn((
        Camera3d::default(),
        Projection::from(PerspectiveProjection {
            fov: REST_FOV,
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

/// Where a ray from `from` along the unit `dir` first meets the terrain
/// within `reach`, the ground under it or the rock over it:
/// `Ok(Some(t))` at that distance along the ray,
/// `Ok(None)` when it flies free, `Err(())` when it crosses ground that
/// is not loaded before meeting any. Read against the tiles' standing
/// heights, or the water over them, so a slope reads at the resolution of
/// its tiles. The ray is
/// in rendered coordinates, read on the map through `origin`.
fn march(from: Vec3, dir: Vec3, reach: f32, map: &Map, origin: &RenderOrigin) -> Result<Option<f32>, ()> {
    for i in 1..=MARCH_STEPS {
        let f = i as f32 / MARCH_STEPS as f32;
        let t = reach * f * f;
        let at = from + dir * t;
        let here = origin.tile_at(map, at);
        let Some(floor) = map.stood(here) else { return Err(()) };
        if at.y <= seen_y(floor, map) || at.y >= roof_y(origin.tile(), at.xz(), floor, map) {
            return Ok(Some(t));
        }
    }
    Ok(None)
}

/// Ground distance ahead the sensor rays reach, and the sweep of yaw
/// offsets either side of the heading and the fan of elevations they are
/// cast at, from the player's eye.
const AHEAD_REACH_WU: f32 = 300.0;
const SWEEP_RAYS: i32 = 2;
const SWEEP_STEP: f32 = 20_f32.to_radians();
const FAN_RAYS: u32 = 8;
const FAN_STEP: f32 = 5_f32.to_radians();
/// Elevation of the lowest ray of the fan: the one that flying free to
/// the reach makes the ground no climb. A little above level, so a plain
/// that rises gently is none.
const OPEN_ELEVATION: f32 = 3_f32.to_radians();
/// Height of the eye the sensor rays are cast from, over the feet.
const EYE_HEIGHT: f32 = 1.5;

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

/// The ground's plane under a player standing at `player`: the gradient
/// fitted to the tiles' standing heights on rings around the feet, capped
/// at the steepest tilt. None where a ring is not loaded. Six directions
/// on each ring make the fit's normal equations diagonal.
fn ground_tilt(player: Vec3, rings: [f32; 2], map: &Map, origin: &RenderOrigin) -> Option<Tilt> {
    let (mut xh, mut zh, mut xx) = (0.0_f32, 0.0_f32, 0.0_f32);
    for radius in rings {
        for k in 0..6 {
            let angle = k as f32 * std::f32::consts::TAU / 6.0;
            let p = Vec2::from_angle(angle) * radius;
            let at = player + Vec3::new(p.x, 0.0, p.y);
            let here = origin.tile_at(map, at);
            let floor = map.stood(here)?;
            let h = seen_y(floor, map) - player.y;
            xh += p.x * h;
            zh += p.y * h;
            xx += p.x * p.x;
        }
    }
    let gradient = Vec2::new(xh / xx, zh / xx);
    Some(gradient.clamp_length_max(TILT_MAX.tan()))
}

/// How steeply the ground ahead climbs, in radians above the horizontal,
/// read by rays from the eye across a sweep about `ahead`, the unit
/// ground direction the view looks along: the
/// steepest elevation at which a ray still meets the ground, over the rays
/// inside the frame's horizontal half-angle `half_width` that agree with
/// most of them on whether there is ground there. Zero where there is
/// none; None where too little of it is loaded to read. What brings the
/// camera down to look up it.
fn climb_ahead(feet: Vec3, ahead: Vec2, half_width: f32, map: &Map, origin: &RenderOrigin) -> Option<f32> {
    let eye = feet + Vec3::Y * EYE_HEIGHT;
    let mut grades = Vec::with_capacity((2 * SWEEP_RAYS + 1) as usize);
    for k in -SWEEP_RAYS..=SWEEP_RAYS {
        let yaw = k as f32 * SWEEP_STEP;
        if yaw.abs() > half_width {
            continue;
        }
        let flat = Vec2::from_angle(yaw).rotate(ahead);
        // The grade along this ray: the steepest elevation at which a ray
        // still meets the ground within the reach; the lowest ray flying
        // free is no climb.
        let mut grade = None;
        for j in 0..FAN_RAYS {
            let up = OPEN_ELEVATION + j as f32 * FAN_STEP;
            let dir = Vec3::new(flat.x * up.cos(), up.sin(), flat.y * up.cos());
            match march(eye, dir, AHEAD_REACH_WU, map, origin) {
                Ok(Some(_)) => grade = Some(up),
                Ok(None) => break,
                Err(()) => return None,
            }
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
    let shift = slid(pose.shift(pose.boom()), eye, map, origin);
    let open = walled(eye + shift, pose.transform(eye, tilt).translation + shift, map, origin);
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
        let Some((next, ..)) = heights_under(Vec3::new(at.x, ground + EYE_HEIGHT, at.z), map, origin) else { return 1.0 };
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

/// The heights under `at`, a rendered point: the ground's; the top of the
/// props on its tile — the tallest solid object in its slots as it is
/// drawn, a tree, a stump or a boulder, standing on the ground there —
/// which is the ground's where none stands; and the water's surface over
/// it, as it is drawn, the sea's where no river or lake stands higher;
/// and where the rock over it begins. The ground is the tile's a thing at
/// the point's height meets (`Map::stood`), so a point in the rock has
/// the ground that rock is the top of over it. None where it is not
/// loaded.
fn heights_under(at: Vec3, map: &Map, origin: &RenderOrigin) -> Option<(f32, f32, f32, f32)> {
    let here = origin.tile_at(map, at);
    let floor = map.stood(here)?;
    let ground = surface_y_from(origin.tile(), at.xz(), floor, map);
    let cover = map.cover_on(floor);
    let tallest = (0..common::TILE_SLOTS as usize)
        .filter_map(|k| solid_extent(cover, here.q, here.r, k))
        .fold(0.0_f32, |top, (_, height)| top.max(height));
    Some((ground, ground + tallest, water_over_y(origin.tile(), at.xz(), floor, map), roof_y(origin.tile(), at.xz(), floor, map)))
}

/// Whether `at`, a rendered point, stands within `clearance` of the
/// ground under it or the rock over it.
fn grounded(at: Vec3, clearance: f32, map: &Map, origin: &RenderOrigin) -> bool {
    heights_under(at, map, origin).is_some_and(|(ground, _, _, roof)| ground + clearance > at.y || at.y + clearance > roof)
}

/// Whether `at`, a rendered point, stands within the boom's clearance of
/// the water's surface.
fn submerged(at: Vec3, map: &Map, origin: &RenderOrigin) -> bool {
    heights_under(at, map, origin).is_some_and(|(_, _, water, _)| water + BOOM_CLEARANCE > at.y)
}

/// Whether `at`, a rendered point, stands within the boom's clearance of
/// the ground, the water or the rock over it, or among the props on its
/// tile.
fn obstructed(at: Vec3, map: &Map, origin: &RenderOrigin) -> bool {
    heights_under(at, map, origin)
        .is_some_and(|(ground, props, water, roof)| ground.max(water) + BOOM_CLEARANCE > at.y || props > at.y || at.y + BOOM_CLEARANCE > roof)
}

/// Whether `pose`'s sightline from the player's eye at `eye` on ground of
/// `tilt` keeps its clearance over the ground along the share `open` of
/// the boom nearest the player, what a lift is asked to clear where a
/// wall stands on the rest, and the camera its clearance over the water:
/// the rig slid over the shoulder as far as the pose's own reach slides
/// it. Water is flat and hides nothing on the way, so only the camera is
/// held over it. Props are not read: the camera is never lifted over a
/// wood, the boom is shortened short of it.
fn sightline_is_clear(pose: &Pose, eye: Vec3, tilt: Tilt, open: f32, map: &Map, origin: &RenderOrigin) -> bool {
    let shift = slid(pose.shift(pose.boom()), eye, map, origin);
    let (head, foot) = (eye + shift, pose.transform(eye, tilt).translation + shift);
    let rise = (STAND_HEIGHT - BOOM_CLEARANCE) * pose.boom() / CAMERA_DISTANCE;
    (open < 1.0 || !submerged(foot, map, origin))
        && (1..=BOOM_SAMPLES).map(|i| i as f32 / BOOM_SAMPLES as f32).take_while(|&t| t <= open).all(|t| {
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

/// How many tiles off a wall hems a tile in.
const HEMMED_TILES: i32 = 3;

/// How far the ground hems in a player on the tile `floor`, nought in the
/// open and one between walls: a wall is a face taller than a jump met
/// within a few tiles' walk, and ground is hemmed in along a line with a
/// wall at both ends. Two such lines of the three close it whole, so the
/// floor of a ravine is, and the foot of a single cliff is not.
fn hemmed(floor: qrz::Qrz, map: &Map) -> f32 {
    let wall = |toward: qrz::Qrz| {
        let mut here = floor;
        for _ in 0..HEMMED_TILES {
            let Some(next) = map.stood(qrz::Qrz { z: here.z + 1, ..here + toward }) else { return false };
            if next.z - here.z > common::grid::JUMP as i32 {
                return true;
            }
            if !common::grid::walked(here.z, next.z) {
                return false;
            }
            here = next;
        }
        false
    };
    let lines = (0..3).filter(|&k| wall(qrz::DIRECTIONS[k]) && wall(qrz::DIRECTIONS[k + 3])).count();
    (lines as f32 / 2.0).min(1.0)
}

/// What the ground makes of the camera for a player standing at a tile's
/// centre, whichever way they face: the plane it sweeps on, and how far
/// it closes in, among trees by the share of the tile and the six about
/// it that stand among them, and between walls by how far those tiles
/// are hemmed in.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Stand {
    tilt: Tilt,
    closed: f32,
}

/// A tile's ideal behind one heading stop: the pose the ground asks for
/// with the player at its centre, pulled by the climb ahead, closed in
/// among trees and lifted clear of what stands on its boom; the climb
/// that pulled it; and the share of its boom clear of props and water.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Ideal {
    pose: Pose,
    climb: f32,
    clearance: f32,
}

/// The ideals round a player, blended by how near each tile's centre is
/// and how far the yaw has turned between two stops.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Blend {
    pose: Pose,
    tilt: Tilt,
    closed: f32,
    climb: f32,
    clearance: f32,
}

/// Every tile's ideal that has been asked for, kept while the map and the
/// frame's shape stand as they did when it was read: an ideal reads the
/// ground hundreds of units out, so any change to the map drops them all.
/// A tile whose ground is not all loaded has none, and is read again.
#[derive(Default)]
pub struct Ideals {
    revision: u64,
    aspect: f32,
    stands: bevy::platform::collections::HashMap<qrz::Qrz, Stand>,
    ideals: bevy::platform::collections::HashMap<(qrz::Qrz, usize), Ideal>,
}

impl Ideals {
    /// Drops what was kept of a map that has changed since, or of a frame
    /// of another shape.
    fn follow(&mut self, map: &Map, aspect: f32) {
        if self.revision != map.revision() || self.aspect != aspect {
            self.stands.clear();
            self.ideals.clear();
            (self.revision, self.aspect) = (map.revision(), aspect);
        }
    }

    /// Where a player stands at the centre of the tile `floor`, as
    /// rendered.
    fn feet(floor: qrz::Qrz, map: &Map, origin: &RenderOrigin) -> Vec3 {
        origin.render_tile(map, qrz::Qrz { z: floor.z + 1, ..floor })
    }

    /// What the ground makes of the camera on the tile `tile`. Under rock
    /// it closes in whole, as it does deep among trees and between walls.
    fn stand(&mut self, tile: qrz::Qrz, map: &Map, origin: &RenderOrigin) -> Option<Stand> {
        if let Some(stand) = self.stands.get(&tile) {
            return Some(*stand);
        }
        let feet = Self::feet(tile, map, origin);
        let among = |q: i32, r: i32| crate::plugins::cover::among_trees(map, q, r) as u32;
        let wooded = || among(tile.q, tile.r) + qrz::DIRECTIONS.iter().map(|d| among(tile.q + d.q, tile.r + d.r)).sum::<u32>();
        // Of the tile and those a walk from it: a wall's top is not about it.
        let about = || qrz::DIRECTIONS.iter().filter_map(|d| map.stood(qrz::Qrz { z: tile.z + 1, ..tile + *d })).filter(|beside| common::grid::walked(tile.z, beside.z));
        let walls = || (hemmed(tile, map) + about().map(|beside| hemmed(beside, map)).sum::<f32>()) / (1 + about().count()) as f32;
        let closed = if map.open(tile) { (wooded() as f32 / 7.0).max(walls()) } else { 1.0 };
        let rings = [0, 1].map(|i| TILT_RINGS_WU[i].lerp(CLOSE_TILT_RINGS_WU[i], closed));
        let stand = Stand { tilt: ground_tilt(feet, rings, map, origin)?, closed };
        self.stands.insert(tile, stand);
        Some(stand)
    }

    /// The ideal of `tile` behind heading stop `stop`, counted as the yaw
    /// is. None where the ground it reads is not all loaded.
    fn ideal(&mut self, tile: qrz::Qrz, stop: usize, map: &Map, origin: &RenderOrigin) -> Option<(Stand, Ideal)> {
        let stand = self.stand(tile, map, origin)?;
        if let Some(ideal) = self.ideals.get(&(tile, stop)) {
            return Some((stand, *ideal));
        }
        let feet = Self::feet(tile, map, origin);
        let eye = feet + Vec3::Y * EYE_HEIGHT;
        let yaw = stop as f32 * ORBIT_STEP;
        let open = Pose::ceiling(yaw);
        let half_width = (self.aspect * (open.fov / 2.0).tan()).atan();
        let climb = climb_ahead(feet, -open.back(), half_width, map, origin)?;
        let mut pose = open.toward(Pose::hill(yaw, climb, stand.tilt), (climb / HILL_GRADE).min(1.0));
        pose.fov = lens_to_hold(&pose, stand.tilt, climb);
        let pose = lifted(pose.toward(Pose::close(yaw), stand.closed), eye, stand.tilt, map, origin);
        // A prop or water on the boom draws the camera in short of it, no
        // nearer than over the shoulder.
        let shift = slid(pose.shift(pose.boom()), eye, map, origin);
        let (head, foot) = (eye + shift, pose.transform(eye, stand.tilt).translation + shift);
        let shoulder = (CLOSE_REACH / pose.reach).min(1.0);
        let clearance = boom_clearance(head, foot, |at| obstructed(at, map, origin)).max(shoulder);
        let ideal = Ideal { pose, climb, clearance };
        self.ideals.insert((tile, stop), ideal);
        Some((stand, ideal))
    }

    /// The pose for a player whose feet are drawn at `feet`, the view
    /// turned to `yaw`: the ideals of the three tiles round the feet,
    /// each by its share of the point, behind the two stops the yaw lies
    /// between, each by how near the yaw is. Where some cannot be read,
    /// the rest; None where none can.
    fn at(&mut self, feet: Vec3, yaw: f32, map: &Map, origin: &RenderOrigin) -> Option<Blend> {
        let turn = yaw.rem_euclid(2.0 * PI) / ORBIT_STEP;
        let stops = [(turn.floor() as usize % ORBIT_STOPS, 1.0 - turn.fract()), ((turn.floor() as usize + 1) % ORBIT_STOPS, turn.fract())];
        let mut blend = Blend { pose: Pose { yaw, elevation: 0.0, fov: 0.0, reach: 0.0, drop: 0.0 }, tilt: Vec2::ZERO, closed: 0.0, climb: 0.0, clearance: 0.0 };
        let mut read = 0.0;
        let level = origin.tile_at(map, feet).z;
        for (tile, near) in map.around(feet) {
            // The tile the player has to do with in each column round it.
            let Some(tile) = map.stood(qrz::Qrz { z: level, ..origin.tile() + tile }) else { continue };
            for (stop, toward) in stops {
                let share = near * toward;
                if share <= 0.0 {
                    continue;
                }
                let Some((stand, ideal)) = self.ideal(tile, stop, map, origin) else { continue };
                blend.pose.elevation += share * ideal.pose.elevation;
                blend.pose.fov += share * ideal.pose.fov;
                blend.pose.reach += share * ideal.pose.reach;
                blend.pose.drop += share * ideal.pose.drop;
                blend.tilt += share * stand.tilt;
                blend.closed += share * stand.closed;
                blend.climb += share * ideal.climb;
                blend.clearance += share * ideal.clearance;
                read += share;
            }
        }
        if read <= 0.0 {
            return None;
        }
        let whole = 1.0 / read;
        blend.pose.elevation *= whole;
        blend.pose.fov *= whole;
        blend.pose.reach *= whole;
        blend.pose.drop *= whole;
        blend.tilt *= whole;
        blend.closed *= whole;
        blend.climb *= whole;
        blend.clearance *= whole;
        Some(blend)
    }
}

/// The level pose a glance is laid over: the ceiling on a flat plane,
/// closed in as far as the trees ask.
fn level_pose(yaw: f32, closed: f32) -> Pose {
    Pose::ceiling(yaw).toward(Pose::close(yaw), closed)
}

/// Where the camera stands for `blend`, the ideals round a player whose
/// eye is at `eye`, under a glance laid `level` of the way over it and
/// raised by `raise`: the pose, the plane it sweeps on, the share of its
/// boom it stands at, and its transform. Whatever the blend and the
/// glance come to, ground or water on the boom still lifts the camera
/// over it and ground still shortens the boom onto it, so the camera
/// never enters either. `held` is a pose to stand at whatever the ground
/// says, the close-up's.
fn stood(blend: &Blend, eye: Vec3, level: f32, raise: f32, held: Option<Pose>, map: &Map, origin: &RenderOrigin) -> (Pose, Tilt, f32, Transform) {
    let tilt = blend.tilt * (1.0 - level);
    let pose = blend.pose.toward(level_pose(blend.pose.yaw, blend.closed), level).looked(raise);
    let pose = held.unwrap_or_else(|| lifted(pose, eye, tilt, map, origin));
    let stand = pose.transform(eye, tilt);
    let shift = slid(pose.shift(pose.boom() * blend.clearance), eye, map, origin);
    let (head, foot) = (eye + shift, stand.translation + shift);
    let ground = boom_clearance(head, foot, |at| grounded(at, BOOM_CLEARANCE, map, origin));
    let clearance = blend.clearance.min(ground);
    (pose, tilt, clearance, Transform { translation: held_off(head + (foot - head) * clearance, map, origin), ..stand })
}

pub fn update(
    mut state: ResMut<CameraPose>,
    mut ideals: Local<Ideals>,
    mut camera: Query<(&mut Projection, &mut Transform), (With<Camera3d>, Without<CloseupCamera>)>,
    actor: Query<(&VisualPosition, &Heading, Option<&Status>, Option<&common_bevy::components::entity_type::EntityType>), (With<crate::components::Viewed>, Without<Camera3d>)>,
    sea: crate::plugins::water::Sea,
    mut look: ResMut<Look>,
    map: Res<Map>,
    diagnostics: Res<DiagnosticsState>,
    settings: Res<common_bevy::settings::Settings>,
    time: Res<Time>,
    render_origin: Res<RenderOrigin>,
) {
    let Ok((visual, &heading, status, typ)) = actor.single() else { return };
    let Ok((mut projection, mut c_transform)) = camera.single_mut() else { return };
    // The visual, not the actor's Transform: the same value the actor is
    // drawn at, whichever of the two systems runs first. Everything here is
    // in rendered coordinates; the map is read through the origin.
    // Afloat on the sea the actor rides the swell, and the view with it.
    let feet = visual.current();
    let feet = feet + Vec3::Y * sea.floats(feet, typ, status);
    let origin = &*render_origin;
    let eye = feet + Vec3::Y * EYE_HEIGHT;
    let dt = time.delta_secs();
    let aspect = match &*projection {
        Projection::Perspective(p) => p.aspect_ratio,
        _ => 1.0,
    };

    // What a key does with the player standing goes by the clock: the yaw
    // turning after the heading and the look, and the glance easing in
    // over the pose while it is held and back out when it is let go.
    let yaw = turned(state.pose.yaw, (stop_yaw(heading) + look.yaw).rem_euclid(2.0 * PI), Status::turn_pace_of(status, &settings), dt);
    state.pose.yaw = yaw;
    state.level = ease(state.level, look.held as u8 as f32, GLANCE_EASE, dt);

    // The rest is where the player stands. Ground not loaded holds the
    // camera as it was.
    ideals.follow(&map, aspect);
    let Some(blend) = ideals.at(feet, yaw, &map, origin) else { return };

    // The look raises or lowers the view from the pose it is laid over,
    // as far as that allows.
    let (lowest, highest) = blend.pose.toward(level_pose(yaw, blend.closed), state.level).raises();
    look.raise = look.raise.clamp(lowest, highest);
    state.raise = ease(state.raise, look.raise, GLANCE_EASE, dt);

    // The close-up holds the boom level with the eye whatever the ground says.
    let held = diagnostics.camera_closeup.then_some(Pose { yaw, elevation: 0.0, fov: CEILING_FOV, reach: 1.0, drop: PLAYER_DROP });
    let (pose, tilt, clearance, stand) = stood(&blend, eye, state.level, state.raise, held, &map, origin);

    (state.pose, state.tilt, state.climb, state.clearance) = (pose, tilt, blend.climb, clearance);
    if let Projection::Perspective(p) = &mut *projection {
        p.fov = pose.fov;
    }
    *c_transform = stand;
}

#[cfg(test)]
mod tests {
    use super::*;
    use common_bevy::{surface::height_y, systems::movement::surface_y};
    use qrz::{Convert, Qrz};

    const WIDE: f32 = 2.0;

    /// Among trees the camera stands near, slid over the shoulder, its
    /// frame's top under the horizon.
    #[test]
    fn the_close_pose_stands_near_over_the_shoulder() {
        for yaw in [0.0, 1.0, 2.5, 4.0] {
            let close = Pose::close(yaw);
            assert!(close.boom() < 0.2 * Pose::rest(yaw).boom(), "boom {}", close.boom());
            assert!(close.shift(close.boom()).length() > 0.5 * SHOULDER_WU, "not over the shoulder");
            assert!(close.pitch(Vec2::ZERO) - close.fov / 2.0 > 0.0, "top ray above the horizon");
        }
    }

    /// Rising ground ahead opens the lens until the frame's top clears
    /// its sightline; level or falling ground leaves the lens alone.
    #[test]
    fn the_lens_opens_to_hold_a_rise_in_the_frame() {
        let rest = Pose::rest(0.0);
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
        let feet = map.convert(Qrz { q: 0, r: 0, z: 1 });
        let plain = climb_ahead(feet, Heading::from_degrees(180.0).to_world_dir(), 0.5, &map, &RenderOrigin::default()).expect("loaded");
        assert_eq!(plain, 0.0);
        let wall = climb_ahead(feet, Heading::NORTH.to_world_dir(), 0.5, &map, &RenderOrigin::default()).expect("loaded");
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
        let tilt = ground_tilt(feet, TILT_RINGS_WU, &map, &RenderOrigin::default()).expect("loaded");
        assert!(tilt.y < -0.2 && tilt.x.abs() < 0.1, "rises toward -z: {tilt:?}");
        let rest = Pose::rest(0.0);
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
        let mut last = Pose::ceiling(0.0).elevation;
        for up in [5, 15, 25, 30] {
            let up = (up as f32).to_radians();
            let hill = Pose::hill(0.0, up, Vec2::ZERO);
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
        assert!(Pose::hill(0.0, up, rising_ahead).elevation > Pose::hill(0.0, up, Vec2::ZERO).elevation, "the plane does part of the work");
    }

    /// Afloat on a lake with the boom level with the eye, the camera would
    /// stand in the water: it is lifted until it stands its clearance over
    /// the surface, its boom at its full length, under a roof the lake runs
    /// on under as in the open.
    #[test]
    fn the_camera_is_lifted_out_of_the_water() {
        use common_bevy::components::entity_type::{decorator::Decorator, EntityType};
        let ground = EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false });
        for roofed in [false, true] {
            let map = Map::new(qrz::Map::new(common::grid::HEX_RADIUS, common::grid::RISE));
            for q in -60..=60 {
                for r in -60..=60 {
                    map.insert(Qrz { q, r, z: if roofed { 60 } else { 0 } }, ground);
                    if roofed {
                        map.insert_under(q, r, common::grid::Floor { ground: 0.into(), roof: 57.into(), water: None }, ground);
                    }
                    map.set_water(Qrz { q, r, z: 0 }, Some(8));
                }
            }
            lifted_out_of(&map);
        }
    }

    /// Holds the camera of one in the water of `map` at the origin to what
    /// [`the_camera_is_lifted_out_of_the_water`] says of it.
    fn lifted_out_of(map: &Map) {
        let origin = RenderOrigin::default();
        let (surface, draft) = (height_y(7.5), 1.5);
        let feet = Vec3::Y * (surface - draft);
        let eye = feet + Vec3::Y * EYE_HEIGHT;
        let level = Pose { elevation: 0.0, ..Pose::ceiling(0.0) };
        assert!(!sightline_is_clear(&level, eye, Vec2::ZERO, 1.0, map, &origin), "level with the eye, the camera stands in the water");
        let up = lifted(level, eye, Vec2::ZERO, map, &origin);
        let camera = up.transform(eye, Vec2::ZERO).translation + up.shift(up.boom());
        assert!(up.elevation > 0.0 && up.boom() == level.boom(), "{up:?}");
        assert!(camera.y >= surface + BOOM_CLEARANCE, "the camera stands at {} over water at {surface}", camera.y);
    }

    /// Facing down ground that rises behind the player more steeply than
    /// the plane follows, the hillside stands on the open pose's boom: the
    /// camera is lifted over it, its boom at its full length and its lens
    /// untouched, until it stands its height over the ground and no higher.
    #[test]
    fn a_hillside_behind_angles_the_camera_up() {
        use common_bevy::components::entity_type::{decorator::Decorator, EntityType};
        let map = Map::new(qrz::Map::new(1.0, 0.8));
        let ground = EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false });
        for q in -60..=60 {
            for r in -60..=60 {
                // Two levels a tile toward +z, behind a player facing north.
                map.insert(Qrz { q, r, z: 2 * (r + q / 2) }, ground);
            }
        }
        let feet = map.convert(Qrz { q: 0, r: 0, z: 1 });
        let eye = feet + Vec3::Y * EYE_HEIGHT;
        let tilt = ground_tilt(feet, TILT_RINGS_WU, &map, &RenderOrigin::default()).expect("loaded");
        let clear = |p: &Pose| sightline_is_clear(p, eye, tilt, 1.0, &map, &RenderOrigin::default());
        let open = Pose::ceiling(0.0);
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

    /// The pose is where the player stands: at a tile's centre behind a
    /// stop it is that tile's ideal, read again it is the same to the bit,
    /// and a step across a tile's edge moves it no more than a step
    /// inside the tile does.
    #[test]
    fn the_pose_is_where_the_player_stands() {
        use common_bevy::components::entity_type::{decorator::Decorator, EntityType};
        let map = Map::new(qrz::Map::new(1.0, 0.8));
        let ground = EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false });
        for q in -220..=220 {
            for r in -220..=220 {
                // Ground rising behind a player facing north, steeper the
                // further back, so every tile's ideal differs.
                let back = r + q / 2;
                map.insert(Qrz { q, r, z: back * back.abs() / 60 }, ground);
            }
        }
        let origin = RenderOrigin::default();
        let mut ideals = Ideals::default();
        ideals.follow(&map, WIDE);
        let floor = map.get_by_qr(0, 0).expect("loaded").0;
        let centre = Ideals::feet(floor, &map, &origin);
        let (stand, ideal) = ideals.ideal(floor, 0, &map, &origin).expect("loaded");
        let here = ideals.at(centre, 0.0, &map, &origin).expect("loaded");
        assert!((here.pose.elevation - ideal.pose.elevation).abs() < 1e-5 && (here.tilt - stand.tilt).length() < 1e-5, "{here:?} is not {ideal:?}");

        let eye = |feet: Vec3| feet + Vec3::Y * EYE_HEIGHT;
        let stands = |ideals: &mut Ideals, feet: Vec3| {
            let blend = ideals.at(feet, 0.3, &map, &origin).expect("loaded");
            stood(&blend, eye(feet), 0.0, 0.0, None, &map, &origin)
        };
        let off = centre + Vec3::new(0.21, 0.0, 0.33);
        assert_eq!(stands(&mut ideals, off), stands(&mut ideals, off), "a standing player's camera moves");
        assert_eq!(stands(&mut ideals, off), stands(&mut Ideals { aspect: WIDE, revision: map.revision(), ..default() }, off), "the kept ideals are not the read ones");

        // Along a walk across several tiles, no step swings the camera
        // far more than the walk's mean step does.
        let (from, to): (Vec3, Vec3) = (centre + Vec3::new(-2.3, 0.0, -3.1), centre + Vec3::new(2.9, 0.0, 3.4));
        let steps = 400;
        let on_ground = |at: Vec3| {
            let under: Qrz = map.convert(at);
            let (floor, _) = map.get_by_qr(under.q, under.r).expect("loaded");
            Vec3::new(at.x, surface_y(at.xz(), floor, &map), at.z)
        };
        let elevations: Vec<f32> = (0..=steps).map(|i| stands(&mut ideals, on_ground(from + (to - from) * (i as f32 / steps as f32))).0.elevation).collect();
        let moved: Vec<f32> = elevations.windows(2).map(|w| (w[1] - w[0]).abs()).collect();
        let (total, most) = (moved.iter().sum::<f32>(), moved.iter().cloned().fold(0.0, f32::max));
        assert!(total > 0.0 && most < 0.05 * total, "one step of {steps} carries {most} of {total}");
    }

    /// The camera reads the ground through the origin's tile, so the same
    /// hillside at the world's origin and millions of tiles out gives the
    /// same tilt, climb, lift and clearance, bit for bit.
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
            let tilt = ground_tilt(feet, TILT_RINGS_WU, &map, &origin).expect("loaded");
            let climb = climb_ahead(feet, Heading::NORTH.to_world_dir(), 0.5, &map, &origin);
            let up = lifted(Pose::ceiling(0.0), eye, tilt, &map, &origin);
            let clear = boom_clearance(eye, up.transform(eye, tilt).translation, |at| obstructed(at, &map, &origin));
            (tilt, climb, up, clear)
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
            let low = Pose { elevation: 0.0, ..Pose::rest(yaw) };
            let (stand, shift) = (low.transform(eye, Vec2::ZERO), low.shift(low.boom()));
            let clear = boom_clearance(eye + shift, stand.translation + shift, |at| obstructed(at, &map, &RenderOrigin::default()));
            assert_eq!(clear, 1.0, "the boom at yaw {yaw} is obstructed at {clear}");
        }
    }

    /// A wood standing on the boom behind a player on level ground — the
    /// bank of a river the player wades up — shortens the boom short of
    /// it, and never lifts the camera over it.
    #[test]
    fn a_wood_behind_shortens_the_boom() {
        use common_bevy::components::entity_type::{decorator::Decorator, EntityType};
        let map = Map::new(qrz::Map::new(1.0, 0.8));
        let wood = (0..common::SITES.len()).fold(common::Cover::NONE, |c, k| c.with(k, common::Content::Pine));
        for q in -40..=40 {
            for r in -40..=40 {
                // A band of pines across the boom, from 15 to 25 units behind
                // a player facing north.
                let behind = map.convert(Qrz { q, r, z: 0 }).z;
                let cover = if (15.0..25.0).contains(&behind) { wood } else { common::Cover::NONE };
                map.insert(Qrz { q, r, z: 0 }, EntityType::Decorator(Decorator { cover, is_solid: false }));
            }
        }
        let origin = RenderOrigin::default();
        let feet = map.convert(Qrz { q: 0, r: 0, z: 1 });
        let eye = feet + Vec3::Y * EYE_HEIGHT;
        let open = Pose::ceiling(0.0);
        assert_eq!(lifted(open, eye, Vec2::ZERO, &map, &origin), open, "lifted over a wood");
        let camera = open.transform(eye, Vec2::ZERO).translation;
        let clear = boom_clearance(eye, camera, |at| obstructed(at, &map, &origin));
        let stands = eye + (camera - eye) * clear;
        assert!(clear < 1.0 && !obstructed(stands, &map, &origin), "stands at {clear} of the boom, {stands:?}");
        assert!(stands.z < 15.0, "stands in or past the wood at {stands:?}");
    }

    /// The view behind each heading looks along it, so the sensor reads
    /// the ground ahead of the player while the look is nothing.
    #[test]
    fn the_view_looks_along_the_heading_and_the_look_turns_it() {
        for slot in 0..ORBIT_STOPS as u8 {
            let heading = Heading::from_slot(slot);
            let ahead = -Pose::ceiling(stop_yaw(heading)).back();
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
        for base in [Pose::ceiling(0.3), Pose::rest(0.3), Pose::close(0.3)] {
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
        camera.translation += pose.shift(pose.boom());
        let p = camera.compute_affine().inverse().transform_point3(eye);
        let half_v = (pose.fov / 2.0).tan();
        Vec2::new(p.x / -p.z / (half_v * WIDE), p.y / -p.z / half_v)
    }

    /// The slide over the shoulder follows the reach the camera has, not
    /// the boom the pose asked for: nothing at full reach, more the
    /// shorter it is, so an obstruction that draws the camera in brings
    /// the shoulder with it.
    #[test]
    fn the_shoulder_follows_the_reach() {
        let pose = Pose::rest(0.4);
        assert_eq!(pose.shift(CAMERA_DISTANCE).length(), 0.0);
        let (near, far) = (pose.shift(4.0).length(), pose.shift(30.0).length());
        assert!(near > far && far > 0.0, "{near} at 4, {far} at 30");
    }

    /// The shoulder moves the player across the frame, not down it: at
    /// full boom the eye is on the frame's centre line, a third of the way
    /// down; drawn in, it is left of it, at the same height.
    #[test]
    fn the_shoulder_moves_the_player_across_the_frame() {
        let level = Pose { elevation: 0.0, ..Pose::rest(1.1) };
        let at_full = eye_in_frame(&level, Vec2::ZERO);
        assert!(at_full.x.abs() < 1e-4 && (at_full.y + PLAYER_DROP).abs() < 0.01, "{at_full:?}");
        let near = Pose { reach: CLOSE_REACH, ..level };
        let drawn_in = eye_in_frame(&near, Vec2::ZERO);
        assert!(drawn_in.x < -0.1, "left of centre: {drawn_in:?}");
        assert!((drawn_in.y - at_full.y).abs() < 0.02, "same height: {drawn_in:?} vs {at_full:?}");
    }

    /// A wall behind the player is never lifted over: walking away from
    /// its foot the boom is let out as the player goes, and no step
    /// carries the camera far more than the walk's mean step does.
    #[test]
    fn a_wall_behind_lets_the_boom_out_as_the_player_leaves_it() {
        use common_bevy::components::entity_type::{decorator::Decorator, EntityType};
        let map = Map::new(qrz::Map::new(1.0, 0.8));
        let ground = EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false });
        for q in -200..=200 {
            for r in -200..=200 {
                map.insert(Qrz { q, r, z: if r + q / 2 <= -30 { 30 } else { 0 } }, ground);
            }
        }
        let origin = RenderOrigin::default();
        let mut ideals = Ideals::default();
        ideals.follow(&map, WIDE);
        let foot = map.convert(Qrz { q: 0, r: 0, z: 1 }) + Vec3::new(0.3, 0.0, -49.0);
        let steps = 600;
        let stands: Vec<(Pose, Vec3)> = (0..=steps).map(|i| {
            let feet = foot + Vec3::Z * (49.0 * i as f32 / steps as f32);
            let blend = ideals.at(feet, PI, &map, &origin).expect("loaded");
            let (pose, _, _, stand) = stood(&blend, feet + Vec3::Y * EYE_HEIGHT, 0.0, 0.0, None, &map, &origin);
            (pose, stand.translation - feet)
        }).collect();
        assert!(stands.iter().all(|(pose, _)| pose.elevation <= CEILING_ELEVATION + 1e-2), "lifted over the wall");
        let moved: Vec<f32> = stands.windows(2).map(|w| w[1].1.distance(w[0].1)).collect();
        let (total, most) = (moved.iter().sum::<f32>(), moved.iter().cloned().fold(0.0, f32::max));
        assert!(total > 30.0 && most < 0.05 * total, "one step of {steps} carries {most} of {total}");
    }

    /// Between two walls the camera closes in, and whichever way it is
    /// turned it stands its width clear of both: no corner of its near
    /// plane is in the rock.
    #[test]
    fn between_walls_the_camera_closes_in_and_stands_clear() {
        use common_bevy::components::entity_type::{decorator::Decorator, EntityType};
        let map = Map::new(qrz::Map::new(1.0, 0.8));
        let ground = EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false });
        for q in -260..=260 {
            for r in -260..=260 {
                map.insert(Qrz { q, r, z: if q.abs() <= 1 { 0 } else { 20 } }, ground);
            }
        }
        let origin = RenderOrigin::default();
        let mut ideals = Ideals::default();
        ideals.follow(&map, WIDE);
        let centre = map.convert(Qrz { q: 0, r: 0, z: 1 });
        let in_rock = |at: Vec3| heights_under(at, &map, &origin).is_some_and(|(ground, ..)| at.y < ground);
        let mut read = 0;
        for side in [0.0, 0.9, -0.9] {
            let feet = centre + Vec3::X * side;
            for stop in 0..ORBIT_STOPS {
                let Some(blend) = ideals.at(feet, stop as f32 * ORBIT_STEP, &map, &origin) else { continue };
                read += 1;
                assert!(blend.closed > 0.9, "open between walls: {blend:?}");
                let (pose, _, _, stand) = stood(&blend, feet + Vec3::Y * EYE_HEIGHT, 0.0, 0.0, None, &map, &origin);
                let (near, half) = (0.25, 0.25 * (pose.fov / 2.0).tan());
                for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                    let corner = stand.translation + stand.forward() * near + stand.right() * (x * half * WIDE) + stand.up() * (y * half);
                    assert!(!in_rock(corner), "stop {stop}, {side} off the middle: a corner of the frame is in the rock");
                }
            }
        }
        assert!(read > ORBIT_STOPS, "too little read");
        // The foot of one cliff is open ground.
        let open = Map::new(qrz::Map::new(1.0, 0.8));
        for q in -20..=20 {
            for r in -20..=20 {
                open.insert(Qrz { q, r, z: if q >= 2 { 20 } else { 0 } }, ground);
            }
        }
        assert_eq!(hemmed(Qrz { q: 0, r: 0, z: 0 }, &open), 0.0);
    }
}
