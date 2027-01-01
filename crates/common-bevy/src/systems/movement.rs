//! Movement physics as pure functions: a position, a heading, the held
//! keys and a duration in; a position, heading, turn clock and airborne
//! state out.
//!
//! The result does not depend on how a duration is split across calls but
//! by what the sums round to, so whatever steps an entity, a tick at a time
//! or a second, takes it to the same place. A player's server and its client
//! come to the same place to the bit: both run its input in the same pieces,
//! through [`advance`], with maths that is the same on every machine
//! ([`common::exact`]). A call is whole milliseconds, and so is every
//! sub-step inside one: whatever changes how a body moves, a turn's step, a
//! jump's top, the ground left, met or a top cleared, does so on the first
//! whole millisecond past it, and a height that changes with time is read
//! at the last one begun. Within a sub-step the walk is solved, straight
//! or round a circle, never stepped. Anything added here must keep that:
//! no per-call smoothing, no per-step constants that are not scaled by `dt`.

use bevy::prelude::*;
use common::body::{Frame, NOSE};
use common::exact::Exact;
use common::grid::{walked, HEX_RADIUS, RISE};
use common::mount::{self, Carry, Dismount, Kind, Momentum};
use qrz::{Convert, Qrz};

use crate::{
    components::{
        entity_type::{actor::{ActorIdentity, Crouch}, EntityType},
        behind::spacing,
        heading::{world_dir, Course, Heading},
        position::Position,
        Air,
    },
    components::status::Status,
    outline::{Outline, Side},
    resources::map::Map,
    settings::{Setting, Settings},
    systems::bodies::{Shut, CLEAR_OF},
};

/// Gravity: how fast a fall gathers speed, in world units per millisecond
/// squared. A fall must outrun a walk down any slope or an entity that
/// leaves the ground on a hillside floats to its foot, and a slope's
/// descent has no bound, so no constant fall speed does. Stated in levels:
/// a slope is so many levels a tile, and a fall through a level takes the
/// same time however tall a level stands.
pub const GRAVITY: f32 = common::throw::PULL * RISE;

/// The fastest a fall drops, in world units per millisecond: gravity
/// gathers speed to it and no further. Stated in levels, as [`GRAVITY`]
/// is, and well past a walk down any slope a tile may be entered from.
pub const TERMINAL_SPEED: f32 = 0.04 * RISE;

/// What slows a jump's rise, in world units per millisecond squared: it
/// leaves the ground at the speed this stops by its top, where the fall
/// takes over from rest, so nothing jolts there. Harder than [`GRAVITY`],
/// or a jump this high would hang.
pub const JUMP_PULL: f32 = 1.0e-4;

/// How long a jump rises, in milliseconds. It climbs one level more than a
/// step does ([`rise`]): a ledge two levels up, never three.
pub const JUMP_DURATION_MS: i16 = 250;

/// How long a wild creature's jump rises in a chase, in milliseconds: it
/// climbs [`common::grid::BOUND`] levels, one more than a player's, never
/// two more.
pub const BOUND_DURATION_MS: i16 = 274;

/// How a body gets from a tile to the one beside it, or over a gap to one
/// past that: what a way may ask of it ([`crate::path`]), and what it does to
/// take the step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Climb {
    /// The most levels apart it steps, up or down: past a walk, a jump up
    /// and a drop down, or for one that [`clings`] a face it goes up and
    /// down. It drops no further than it climbs, so whatever it steps onto
    /// it can step back from.
    pub levels: i32,
    /// Whether it goes over a blockade
    pub blockades: bool,
    /// How it gets over a gap
    pub gap: Gap,
    /// The tiles about it a foe's body shuts, which it steps onto by nothing
    pub shut: Shut,
}

/// How a body gets over a gap: tiles that fall away further than a walk from
/// the ground on either side of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gap {
    /// It goes round
    None,
    /// At a jump, over one a tile wide, as far as its jump carries it: its own
    /// `speed`, in world units a millisecond, and how far ahead of its
    /// position its nose is
    Leaps { speed: f32, nose: f32 },
    /// Stretched across, where it cannot cling its way down and up again: over
    /// one less than `out` wide, past which more of it hangs over than lies on
    /// the ground. It stands `height` high, and takes twice that along the
    /// ground to come round from down one face to up another
    Strides { out: f32, height: f32 },
}

impl Climb {
    /// On foot, off the ground nowhere: a settler, a wagon.
    pub const WALK: Climb = Climb { levels: 1, blockades: false, gap: Gap::None, shut: Shut::NONE };
    /// By a player's jump: a herd on its way.
    pub const JUMP: Climb = Climb { levels: common::grid::JUMP as i32, blockades: false, gap: Gap::None, shut: Shut::NONE };
    /// By all a wild creature has: a chase, and the way home from one.
    pub const BOUND: Climb = Climb { levels: common::grid::BOUND as i32, blockades: true, gap: Gap::None, shut: Shut::NONE };

    /// This as the body laid out as `frame` that goes `speed` world units a
    /// millisecond has it: one that [`clings`] by that and never by a jump,
    /// and any other over what gaps its jump carries it.
    pub fn by(self, frame: Option<&Frame>, speed: f32) -> Climb {
        match frame.filter(|frame| clings(Some(frame))) {
            Some(frame) => Climb { levels: ((frame.hind() / RISE).ceil() as i32 - 1).max(1), blockades: true, gap: Gap::Strides { out: (frame.rear - NOSE) / 2.0, height: frame.height }, ..self },
            None => Climb { gap: Gap::Leaps { speed, nose: frame.map_or(0.0, |_| NOSE) }, ..self },
        }
    }

    /// The most levels apart anything wild steps: by a jump, or clinging to
    /// the face as the longest body does that so goes. What is higher stops
    /// every one of them, up and down.
    pub fn most() -> i32 {
        common::body::frames().map(|frame| Climb::BOUND.by(Some(&frame), 0.0).levels).fold(Climb::BOUND.levels, i32::max)
    }

    /// This round the bodies that shut tiles to it, as `shut` has them
    pub fn round(self, shut: Shut) -> Climb {
        Climb { shut, ..self }
    }

    /// Whether it steps from the floor tile `from` onto `onto`, one beside it
    /// ([`Climb::takes`]) or one past a gap ([`Climb::crosses`]).
    pub fn goes(self, map: &Map, from: Qrz, onto: Qrz) -> bool {
        if from.flat_distance(&onto) == 1 { self.takes(map, from, onto) } else { self.crosses(map, from).contains(&onto) }
    }

    /// The floor tiles it comes to straight over a gap from the floor tile
    /// `from`: past tiles that every one fall away from it further than a
    /// walk, to whatever depth, with nothing in them that fills them, and the
    /// last of them from that too, or it is walked up onto from there. One that
    /// may cling its way down and up again crosses none.
    pub fn crosses(self, map: &Map, from: Qrz) -> Vec<Qrz> {
        if self.gap == Gap::None || is_full(map, from) {
            return Vec::new();
        }
        let level = |floor: Qrz| standing_level(floor, 0.0, map);
        let across = |way: &Qrz| {
            let floor = |n: i32| map.stood(Qrz { z: from.z + 1, ..from + *way * n });
            let mut gap = vec![floor(1).filter(|&tile| from.z - level(tile) > 1 && !is_full(map, tile))?];
            let far = loop {
                let next = floor(gap.len() as i32 + 1).filter(|&tile| !is_full(map, tile))?;
                if from.z - level(next) <= 1 {
                    break Some(next).filter(|&far| !self.shut.holds(far))?;
                }
                gap.push(next);
                if gap.len() as f32 * spacing() >= self.widest() {
                    return None;
                }
            };
            if level(far) - level(gap[gap.len() - 1]) <= 1 {
                return None;
            }
            let wide = gap.len() as f32 * spacing();
            let up = far.z - from.z;
            let goes = match self.gap {
                Gap::None => false,
                Gap::Leaps { speed, nose } => {
                    let longest = if self.levels > common::grid::JUMP as i32 { BOUND_DURATION_MS } else { JUMP_DURATION_MS };
                    // It leaves the ground from the edge or from short of it,
                    // as far as the middle of its tile
                    up.abs() as f32 * map.rise() + leap_over(wide + spacing() / 2.0, nose, speed) <= rise(longest as f32)
                }
                Gap::Strides { height, .. } => {
                    let down = self.takes(map, from, gap[0]) && self.takes(map, gap[gap.len() - 1], far) && gap.windows(2).all(|two| walked(two[0].z, two[1].z));
                    walked(from.z, far.z) && !(down && wide >= 2.0 * height)
                }
            };
            goes.then_some(far)
        };
        qrz::DIRECTIONS.iter().filter_map(across).collect()
    }

    /// How wide a gap must be to be past it, in world units.
    fn widest(self) -> f32 {
        match self.gap {
            Gap::None => 0.0,
            Gap::Leaps { .. } => 1.5 * spacing(),
            Gap::Strides { out, .. } => out,
        }
    }

    /// Whether it steps from the floor tile `from` onto `onto`, a floor of
    /// a column beside it. A blockade's top is to be cleared from where it
    /// stands, so one on a rise may be too high.
    pub fn takes(self, map: &Map, from: Qrz, onto: Qrz) -> bool {
        let up = onto.z - from.z;
        up.abs() <= self.levels && !self.shut.holds(onto) && (!is_full(map, onto) || self.blockades && blockaded(map, onto) && up + BLOCKADE_LEVELS <= self.levels)
    }

    /// How high feet on the floor tile `from` must rise to be over `onto`,
    /// or what is built there.
    pub fn height(map: &Map, from: Qrz, onto: Qrz) -> f32 {
        (onto.z - from.z) as f32 * map.rise() + if blockaded(map, onto) { common::building::BLOCKADE_HEIGHT } else { 0.0 }
    }

    /// How long a jump rises that takes a body from the floor tile `from`
    /// onto `onto`, or over what stands there; none for a step it walks or
    /// drops down.
    pub fn rises(map: &Map, from: Qrz, onto: Qrz) -> Option<i16> {
        let levels = onto.z - from.z + if blockaded(map, onto) { BLOCKADE_LEVELS } else { 0 };
        match levels {
            ..=1 => None,
            2 => Some(JUMP_DURATION_MS),
            _ => Some(BOUND_DURATION_MS),
        }
    }
}

/// How many levels a jump must clear over a blockade's own tile.
const BLOCKADE_LEVELS: i32 = (common::building::BLOCKADE_HEIGHT / RISE) as i32 + 1;

/// Whether a player's blockade stands on the tile at `floor`.
pub fn blockaded(map: &Map, floor: Qrz) -> bool {
    common::building::standing(map.cover_on(floor)).is_some_and(|construct| construct.kind == common::building::Kind::Blockade)
}

/// How high what stands on the tile at `floor` stands that a body that clings
/// ([`clings`]) goes over the top of as over ground: a blockade.
fn topped(floor: Qrz, map: &Map) -> f32 {
    if blockaded(map, floor) { common::building::BLOCKADE_HEIGHT } else { 0.0 }
}

/// Whether a body laid out as `frame` clings to what it goes over: one that
/// slinks ([`Frame::slinks`]). A face lower than the two points it stands by
/// are apart is ground to it, stood on edge: it goes up one it goes into and
/// down one it goes over, at its pace, and stops on it as anywhere; and so is
/// a blockade, as high as its points. It leaves the ground for neither.
pub fn clings(frame: Option<&Frame>) -> bool {
    frame.is_some_and(Frame::slinks)
}

/// How far a jump rises past the height it comes down on to carry a body as
/// far as `wide`, at `speed`, with its nose `nose` ahead of its position.
pub fn leap_over(wide: f32, nose: f32, speed: f32) -> f32 {
    over_for(1.1 * (wide + nose) / speed.max(1e-6))
}

/// The height a body that clings lies at over the level of `tile`, at `xz`
/// from that tile's centre, over `floor`: [`support_y_from`]'s, or on top of
/// a blockade there.
pub fn clung_y_from(tile: Qrz, xz: Vec2, floor: Qrz, draft: f32, map: &Map) -> f32 {
    support_y_from(tile, xz, floor, draft, map) + topped(floor, map)
}

/// Whether between the floor tiles `a` and `b` beside it a body that clings
/// has a face to go up or down.
pub fn is_face(a: Qrz, b: Qrz, draft: f32, map: &Map) -> bool {
    !walked(standing_level(a, draft, map), standing_level(b, draft, map)) || blockaded(map, a) != blockaded(map, b)
}

/// How fast a glide sinks, in world units per millisecond
/// (`Setting::GlideSink`).
fn glide_sink(settings: &Settings) -> f32 {
    settings.share(Setting::GlideSink) * RISE / 1000.0
}

/// How far below level a glide's way falls, in radians: its sink against
/// the pace it carries its bearer ahead at.
pub fn glide_fall(settings: &Settings) -> f32 {
    (glide_sink(settings) / (MOVEMENT_SPEED * settings.share(Setting::GlidePace))).atan()
}

/// What a press of the jump key makes of `air`, once, as the input that
/// carries it opens, for the actor `typ` names: a jump begun from the
/// ground, and in the air its second mount got on ([`Status::second`]), or off
/// again. A glider opened ends a jump's ascent there, and let go it falls from
/// the age gravity has gathered the glide's sink by, so the drop carries on
/// from the speed it had. Skis leave the jump or the fall as it was, and
/// `carry` is then the speed it went at, on foot or riding, the way `course`
/// has it. On its skis, with the ground only now gone from under it, the press
/// is the jump it was late for. One that has begun its jump and not left the ground
/// has nothing to get on yet, and a dash is gone through with. Whatever it rode
/// it is off by the same press. One struck lately gets on nothing
/// ([`Status::shake`]). `status` is left as the
/// press leaves the actor, for this input and every one after it.
pub fn press(air: Air, course: Option<Course>, typ: Option<&EntityType>, status: &mut Status, carry: &mut Carry, settings: &Settings) -> Air {
    match air {
        Air::Grounded => jump(ActorIdentity::crouch_of(typ, Some(&*status), settings), JUMP_DURATION_MS),
        Air::Crouching { .. } | Air::Dashing { .. } | Air::Striding { .. } => air,
        Air::Falling(_) if status.mounted == Some(status.second) && carry.may_jump() => {
            *carry = carry.jumps();
            Air::Rising(JUMP_DURATION_MS)
        }
        Air::Rising(_) | Air::Falling(_) if status.mounted == Some(status.second) => {
            status.mounted = None;
            air
        }
        Air::Rising(_) | Air::Falling(_) if status.is_shaken() => air,
        Air::Rising(_) | Air::Falling(_) if status.second == Kind::Glider => {
            status.mounted = None;
            Air::Gliding
        }
        Air::Rising(_) | Air::Falling(_) => {
            let went = status.mounted.map_or(100, |kind| settings.get(kind.ride().pace));
            *carry = Carry::at(if course.is_some_and(|course| !course.aback()) { went } else { 0 });
            status.mounted = Some(status.second);
            air
        }
        Air::Gliding => dropped(settings),
    }
}

/// The air of one whose glider is gone from over it: a fall of the age that
/// has gathered the glide's sink.
fn dropped(settings: &Settings) -> Air {
    Air::Falling((glide_sink(settings) / GRAVITY) as i16)
}

/// `air` as what struck its actor leaves it: no glider holds one up that is
/// shaken ([`Status::shake`]). Asked before an input is run, by the server of
/// each piece and by the client as it replays.
pub fn shaken_off(air: Air, status: &Status, settings: &Settings) -> Air {
    if air == Air::Gliding && status.is_shaken() { dropped(settings) } else { air }
}

/// A jump begun on the ground: its `crouch`, where that has any length, and
/// a rise of `rises` milliseconds behind it.
pub fn jump(crouch: Crouch, rises: i16) -> Air {
    if crouch.ms > 0 { Air::Crouching { left: crouch.ms, pace: crouch.pace, rises } } else { Air::Rising(rises) }
}

/// What a press of the dash key makes of `air`, once, as the input that
/// carries it opens: a dash the way its `course` goes from `heading`, back
/// for one that travels no way, since what it dashes from it faces. Only
/// from the ground, and not mounted.
pub fn dash(air: Air, course: Option<Course>, heading: Heading, status: &Status, settings: &Settings) -> Air {
    match air {
        Air::Grounded if status.mounted.is_none() => {
            let way = course.unwrap_or(Course::BACK).along(heading);
            Air::Dashing { left: settings.lasts(Setting::DashTime).as_millis() as i16, way }
        }
        _ => air,
    }
}

/// How long a sprint outlasts having no way to go, in milliseconds: fingers
/// that go from one arrow to another leave both up for a moment, and that is
/// no stop.
pub const SPRINT_LAPSE_MS: u16 = 150;

/// The share of its speed a body goes at along `course`: whole ahead, less
/// to a side (`Setting::SidePace`), halfway between the two, and least
/// giving ground ([`BACK_PACE`]).
fn course_pace(course: Course, settings: &Settings) -> f32 {
    if course.aback() {
        return BACK_PACE;
    }
    1.0 - (1.0 - settings.share(Setting::SidePace)) * 2.0 * course.aside()
}

/// Longest sub-step in milliseconds: how far one walk goes, and so how many
/// faces it may meet ([`FACES_PER_WALK`]).
pub const PHYSICS_TIMESTEP_MS: i16 = 125;

/// How often the server moves what it moves, in milliseconds. A client is told
/// after each where that left an entity, and has it come there over the next.
pub const SERVER_TICK_MS: u16 = 125;

/// Base movement speed in world units per millisecond
pub const MOVEMENT_SPEED: f32 = 0.0075;

/// The share of its speed an entity keeps backing away: less than it runs,
/// so fleeing what it faces costs the turn to run from it.
pub const BACK_PACE: f32 = 0.35;

/// Keeps the burden effect on every entity whose bag weighs past the limit:
/// on the server for every player, on the client for its own, whose bag it
/// holds. A remote entity's comes with its intent.
pub fn update_burden(
    settings: Res<Settings>,
    mut bags: Query<(Ref<crate::components::equipment::Inventory>, Ref<crate::components::equipment::Equipment>, &mut Status)>,
) {
    for (bag, worn, mut status) in &mut bags {
        if !bag.is_changed() && !worn.is_changed() && !settings.is_changed() {
            continue;
        }
        let burden = bag.is_burdened(&worn, &settings);
        if status.burden != burden {
            status.burden = burden;
        }
    }
}

/// Milliseconds of input time between steps of a held turn key at whole
/// pace, and the least time between any two steps: a tap after a rest turns
/// at once, and a hammered key turns no faster than a held one. A turn pace
/// scales it ([`turn_interval_ms`]). Longer than a tap is held, or a tap
/// turns two steps.
pub const TURN_REPEAT_MS: u16 = 150;

/// Milliseconds between steps of a held turn at `pace`, the share of its
/// turn an actor's status effects leave it ([`Status::turn_pace`]): a slowed
/// actor turns as much slower as it walks. None at no pace, a root or a
/// hold, which leave it no turning. Never longer than [`TURN_RESTED_MS`].
pub fn turn_interval_ms(pace: f32) -> Option<u16> {
    (pace > 0.0).then(|| (TURN_REPEAT_MS as f32 / pace).round().clamp(1.0, TURN_RESTED_MS as f32) as u16)
}

/// The turn clock of an actor long at rest, and the most it counts to: past
/// every interval, so a tap after a rest steps at once at any pace, though
/// the slow landed during the rest. The longest `dt` the physics takes.
pub const TURN_RESTED_MS: u16 = i16::MAX as u16;

/// The fullness at which a tile refuses entry: more than half its
/// [`common::TILE_SLOTS`] held by solid things, so two trees close it.
pub const COVER_FULL: u8 = 4;

/// The fullness a walker crosses at full pace: one tree's slots.
pub const COVER_FREE: u8 = 2;

/// A walker's pace through a tile as a share of full, by the tile's
/// fullness: [`COVER_FREE`] costs nothing, and from there the pace eases
/// to `Setting::ThicketPace` one short of full. Full is refused in
/// [`is_tile_blocked`], never slowed to nothing.
pub fn pace(fullness: u8, settings: &Settings) -> f32 {
    let span = COVER_FULL - 1 - COVER_FREE;
    let n = fullness.saturating_sub(COVER_FREE).min(span) as f32;
    1.0 - n / span as f32 * (1.0 - settings.share(Setting::ThicketPace))
}

/// Whether the solid things on the tile at `floor` fill it, so nothing
/// walks in.
pub fn is_full(map: &Map, floor: Qrz) -> bool {
    map.cover_on(floor).fullness() >= COVER_FULL
}

/// How far a fall `fallen_ms` old drops over its next `dt` milliseconds:
/// the integral of the speed gravity has built up to [`TERMINAL_SPEED`], so
/// a fall sliced any way drops the same.
pub fn fall(fallen_ms: f32, dt: f32) -> f32 {
    let gathering = (TERMINAL_SPEED / GRAVITY - fallen_ms).clamp(0.0, dt);
    GRAVITY * (fallen_ms * gathering + gathering * gathering / 2.0) + TERMINAL_SPEED * (dt - gathering)
}

/// The levels a player falls unhurt, and those that take all its health.
fn hurting(settings: &Settings) -> (f32, f32) {
    let safe = settings.get(Setting::SafeFall) as f32;
    (safe, (settings.get(Setting::DeadlyFall) as f32).max(safe + 1.0))
}

/// The share of a player's whole health that coming down from a fall
/// `fell_ms` old takes ([`MovementOutput::fell_ms`]): the same for every
/// player, whatever its level and its build.
pub fn hurt(fell_ms: u16, settings: &Settings) -> f32 {
    let (safe, deadly) = hurting(settings);
    ((fall(0.0, fell_ms as f32) / RISE - safe) / (deadly - safe)).clamp(0.0, 1.0)
}

/// The seconds a hit keeps a player off its second mount
/// ([`Status::shake`]): those of a fall that takes half its health, so one
/// struck off its glider has fallen that far before it can open it again.
pub fn shakes(settings: &Settings) -> f32 {
    let (safe, deadly) = hurting(settings);
    fall_time((safe + deadly) / 2.0 * RISE, 0.0).ceil() / 1000.0
}

/// How long a fall `fallen_ms` old takes to drop `height` more, in
/// milliseconds.
pub fn fall_time(height: f32, fallen_ms: f32) -> f32 {
    let height = height.max(0.0);
    let gathering = (TERMINAL_SPEED / GRAVITY - fallen_ms).max(0.0);
    let gathered = fall(fallen_ms, gathering);
    if height > gathered {
        return gathering + (height - gathered) / TERMINAL_SPEED;
    }
    let v = GRAVITY * fallen_ms;
    ((v * v + 2.0 * GRAVITY * height).sqrt() - v) / GRAVITY
}

/// How far a jump with `left_ms` milliseconds of its rise to go climbs yet.
pub fn rise(left_ms: f32) -> f32 {
    JUMP_PULL * left_ms * left_ms / 2.0
}

/// The air of one a bouncer throws so many `levels` up: a fall from before
/// its top, which the pull that ends the way up begins (`common::throw`).
pub fn thrown(levels: u8) -> Air {
    Air::Falling(-(common::throw::lasts(levels as f64).round() as i16))
}

/// How wide a bouncer is, from its middle, in world units, as it is drawn:
/// a player whose feet come over it is thrown.
pub const BOUNCER_RADIUS: f32 = 0.75;

/// How fast one in the air with no way held drifts to the middle of a bouncer,
/// against its run ([`Walker::drawn`]): from the next tile it is there before the
/// top of a throw as high as the world lays them.
const DRIFTS: f32 = 0.25;

/// How long a jump rises that climbs `height`, in milliseconds.
pub fn rise_time(height: f32) -> f32 {
    (2.0 * height.max(0.0) / JUMP_PULL).sqrt()
}

/// How steep the steepest ground that is walked is, a height to a distance: a
/// level a tile.
const STEEPEST: f32 = RISE / (HEX_RADIUS * 1.732_050_8);

/// The air of one that leaves the ground going up at `climbs`, in world units a
/// millisecond, or down: a fall so long begun, or so long before its top.
fn launched(climbs: f32) -> Air {
    Air::Falling((-climbs / GRAVITY).round().clamp(-2000.0, 2000.0) as i16)
}

/// How far past a height a jump climbs that is over it for `ms`
/// milliseconds, going up and coming down.
pub fn over_for(ms: f32) -> f32 {
    let root = ms / ((2.0 / JUMP_PULL).sqrt() + (2.0 / GRAVITY).sqrt());
    root * root
}

/// World height of the standing level over `floor`: one z-level up.
pub fn standing_y(floor: Qrz, map: &Map) -> f32 {
    let standing: Vec3 = map.convert(Qrz { z: floor.z + 1, ..floor });
    standing.y
}

/// Height of the terrain surface under `world_xz`, standing on `floor` — the
/// same fan surface the mesh draws (`surface::surface_y`), so an entity's
/// feet stay on what is rendered, across tile edges and up to a cliff's
/// face. Whether a tile may be entered is decided on tile z elsewhere; this
/// only says how high the ground is. The point is a world vector, so the
/// sample is as exact as that vector; the walk uses [`surface_y_from`].
pub fn surface_y(world_xz: Vec2, floor: Qrz, map: &Map) -> f32 {
    let floor_centre: Vec3 = map.convert(floor);
    floor_centre.y + surface_y_from(floor, world_xz - floor_centre.xz(), floor, map)
}

/// The surface's height over the level of `tile`, under a point given as
/// `xz` from that tile's centre: the walk's frame. Every height and
/// distance is taken as a difference from `tile`, so the sample is exact
/// however far out, or up, the tile is.
pub fn surface_y_from(tile: Qrz, xz: Vec2, floor: Qrz, map: &Map) -> f32 {
    under_fan(tile, xz, floor, ground_fan(tile, floor, map), map)
}

/// The heights of the surface over the level of `tile` at the centre and
/// the corners of `floor`.
fn ground_fan(tile: Qrz, floor: Qrz, map: &Map) -> (f32, [f32; 6]) {
    let from = |g: common::grid::Ground| common::grid::Ground { z: g.z - tile.z, ..g };
    // Beside it, each column's tile that one standing on the floor has
    // to do with: the ground it runs on into, or the wall it meets.
    let beside = |q: i32, r: i32| map.stood(Qrz { q, r, z: floor.z + 1 }).map(|tile| from(map.ground_of(tile)));
    crate::surface::surface_fan((floor.q, floor.r), from(map.ground_of(floor)), beside)
}

/// The height of a fan of `floor`'s, its centre's and its corners', under
/// `xz` from the centre of `tile`.
fn under_fan(tile: Qrz, xz: Vec2, floor: Qrz, (centre, corners): (f32, [f32; 6]), map: &Map) -> f32 {
    crate::surface::fan_height(xz, &map.outline(tile, floor), centre, corners)
}

/// The water's surface at the middle of the tile `floor` as a height over
/// the level of `tile`, where it is drawn (`surface::water_under`); None
/// where it is dry. What is read for the tile: whether it floats a body,
/// how deep it is waded.
fn water_y_from(tile: Qrz, floor: Qrz, map: &Map) -> Option<f32> {
    map.water_over(floor).map(|w| crate::surface::height_y(crate::surface::water_under(w.above(tile.z), -(tile.z as f32))))
}

/// The water's surface under a point given as `xz` from the centre of
/// `tile`, over `floor`, as a height over the level of `tile`: the fan the
/// water's mesh draws, its corners met between the tiles' waters by the
/// corner rule as the ground's are, so a body rides a river's slope where
/// it is drawn. None where `floor` is dry.
pub fn water_y_under(tile: Qrz, xz: Vec2, floor: Qrz, map: &Map) -> Option<f32> {
    Some(under_fan(tile, xz, floor, water_fan(tile, floor, map)?, map))
}

/// The heights of the water's surface over the level of `tile` at the
/// centre and the corners of `floor`; None where it is dry.
fn water_fan(tile: Qrz, floor: Qrz, map: &Map) -> Option<(f32, [f32; 6])> {
    let from = |g: common::grid::Ground| common::grid::Ground { z: g.z - tile.z, ..g };
    let water = map.water_over(floor)?;
    let own = from(water).above(0);
    let y = |z: f32| crate::surface::height_y(crate::surface::water_under(z, -(tile.z as f32)));
    // Beside it, the water of the tile one afloat here has to do with.
    let beside = |q: i32, r: i32| map.stood(Qrz { q, r, z: water.z }).and_then(|tile| map.water_over(tile)).map(from);
    let corners = crate::surface::cell_corner_zs((floor.q, floor.r), beside);
    Some((y(own), corners.map(|z| y(z.unwrap_or(own)))))
}

/// Where the rock over `floor` begins under a point given as `xz` from the
/// centre of `tile`, as a height over the level of `tile`: the fan the
/// mesh draws it by, its corners met with the rock over the tiles beside
/// it by the corner rule. None where `floor` lies open to the sky.
pub fn roof_y_under(tile: Qrz, xz: Vec2, floor: Qrz, map: &Map) -> Option<f32> {
    let from = |g: common::grid::Ground| common::grid::Ground { z: g.z - tile.z, ..g };
    let own = from(map.roof_over(floor)?);
    let beside = |q: i32, r: i32| map.stood(Qrz { q, r, z: floor.z + 1 }).and_then(|tile| map.roof_over(tile)).map(from);
    Some(under_fan(tile, xz, floor, crate::surface::surface_fan((floor.q, floor.r), own, beside), map))
}

/// How far rock shuts the sky out over `floor` at a point given as `xz` from
/// the centre of `tile`, none to whole, as the mesh tells it of the floor
/// drawn there. None where `floor` lies open to the sky.
pub fn shut_under(tile: Qrz, xz: Vec2, floor: Qrz, map: &Map) -> f32 {
    let Some(roof) = map.roof_over(floor) else { return 0.0 };
    let over = |(dq, dr): (i32, i32)| map.stood(Qrz { q: floor.q + dq, r: floor.r + dr, z: floor.z + 1 }).is_none_or(|there| map.roof_over(there).is_some() || there.z >= roof.z);
    let corners = common::corner::CORNER_NEIGHBOURS.map(|beside| crate::surface::shut_at(beside.map(over)));
    under_fan(tile, xz, floor, (1.0, corners), map)
}

/// The height an actor whose body floats at `draft` is held at over the
/// level of `tile`, at `xz` from that tile's centre, over `floor`: the
/// surface, or where the water stands more than its draft over it, the
/// water less its draft, its waterline on the water's surface. Water is a
/// floor to a body it floats, and walked through by one it does not.
pub fn support_y_from(tile: Qrz, xz: Vec2, floor: Qrz, draft: f32, map: &Map) -> f32 {
    let ground = surface_y_from(tile, xz, floor, map);
    water_y_under(tile, xz, floor, map).map_or(ground, |water| ground.max(water - draft))
}

/// The height [`support_y_from`] gives, and the steepest what holds an
/// actor climbs anywhere over `floor`, a height to a distance.
fn support_from(tile: Qrz, xz: Vec2, floor: Qrz, draft: f32, map: &Map) -> (f32, f32) {
    let of = |fan: (f32, [f32; 6])| (under_fan(tile, xz, floor, fan, map), crate::surface::fan_steepness(&map.outline(tile, floor), fan.0, fan.1));
    let ground = of(ground_fan(tile, floor, map));
    water_fan(tile, floor, map).map(of).map_or(ground, |water| (ground.0.max(water.0 - draft), ground.1.max(water.1)))
}

/// The height [`support_y_from`] holds an actor at, at the world point
/// `world_xz` over `floor`, as [`surface_y`] is to [`surface_y_from`].
pub fn support_y(world_xz: Vec2, floor: Qrz, draft: f32, map: &Map) -> f32 {
    let floor_centre: Vec3 = map.convert(floor);
    floor_centre.y + support_y_from(floor, world_xz - floor_centre.xz(), floor, draft, map)
}

/// Whether the water over `floor` stands deeper than `draft` over its
/// level, so a body that floats at `draft` swims there.
pub fn floats(floor: Qrz, draft: f32, map: &Map) -> bool {
    water_y_from(floor, floor, map).is_some_and(|water| water - draft > map.rise())
}

/// Whether an actor at `position`, whose body floats at `draft`, is held up
/// by the water there rather than the ground: it swims, and in the air it
/// is over water that will take it back.
pub fn swimming(position: Position, draft: f32, map: &Map) -> bool {
    map.stood(position.reached(map)).is_some_and(|floor| {
        let xz = position.offset.xz();
        support_y_from(position.tile, xz, floor, draft, map) > surface_y_from(position.tile, xz, floor, map)
    })
}

/// The level an actor whose body floats at `draft` stands at over `floor`,
/// for what it may enter and where it falls: the floor's own, or where the
/// water floats it, the highest level the water's surface covers, so a
/// bank one level above that is walked out onto and one two above is
/// jumped.
fn standing_level(floor: Qrz, draft: f32, map: &Map) -> i32 {
    match map.water_over(floor) {
        Some(w) if floats(floor, draft, map) => floor.z.max(crate::surface::water_z(w.z).floor() as i32),
        _ => floor.z,
    }
}

/// A walker's pace through the water over `floor`, as a share of its pace
/// on land, for a body that floats at `draft`: it eases from whole on dry
/// ground as the water deepens over the tile's level, to
/// `Setting::SwimPace` where the body floats. Read for the tile, as its
/// fullness is.
pub fn wading(floor: Qrz, draft: f32, settings: &Settings, map: &Map) -> f32 {
    let depth = water_y_from(floor, floor, map).map_or(0.0, |water| water - map.rise());
    1.0 - (1.0 - settings.share(Setting::SwimPace)) * (depth / draft).clamp(0.0, 1.0)
}

#[derive(Clone, Copy, Debug)]
pub struct MovementInput {
    pub position: Position,
    /// The facing, which its course is against.
    pub heading: Heading,
    /// Which way it goes, None for one that stands
    pub course: Option<Course>,
    /// Bearings the heading steps per repeat: -1 counter-clockwise, 0, 1
    /// clockwise.
    pub turn: i8,
    /// Milliseconds since the heading last stepped, at most
    /// [`TURN_RESTED_MS`]: it counts on at any pace, a root's included, so
    /// the first turn after a rest at least the interval at its pace
    /// ([`turn_interval_ms`]) steps at once.
    pub since_step_ms: u16,
    pub airtime: Air,
    /// Its own speed, in world units per millisecond, before its pace
    pub movement_speed: f32,
    /// The share of its speed its status effects leave it
    /// ([`Status::pace_of`]); it scales the walk
    pub pace: f32,
    /// The share of its turn its status effects leave it
    /// ([`Status::turn_pace_of`]); it scales the turn clock
    pub turn_pace: f32,
    /// Whether the walker is a player's pill, which goes round the
    /// footprints of what stands in a tile and is barred by what is built
    /// at any height; anything else walks through the footprints, only a
    /// tile's own rules stop it, and in a jump high enough it comes over a
    /// blockade ([`Climb`]).
    pub collides: bool,
    /// How a body on four legs is laid out along its trunk
    /// ([`ActorIdentity::frame`](crate::components::entity_type::actor::ActorIdentity::frame)):
    /// a face that refuses it holds it by whichever end goes first, its
    /// nose or its rear, one it has turned its nose into it steps back
    /// from, and its hind legs hold it up where its position is past an
    /// edge. One longer than a tile does none of that: it [`clings`]. None on
    /// two legs.
    pub frame: Option<Frame>,
    /// The bearing its trunk lies along ([`Turn::trunk`](crate::components::Turn))
    pub trunk: f32,
    /// How deep water must stand to float it, in world units
    /// ([`ActorIdentity::draft`](crate::components::entity_type::actor::ActorIdentity::draft)):
    /// shallower it wades, deeper it swims on the surface. Infinite for a
    /// body that never floats.
    pub draft: f32,
    /// The tiles shut to it: where a foe lies, and what a creature's way goes
    /// past
    pub shut: Shut,
    /// How long the sprint it is at outlasts having no way to go
    /// ([`Turn::sprint_ms`](crate::components::Turn)). A dash leaves it whole
    /// ([`SPRINT_LAPSE_MS`]), and it is whole again while it goes on, on the
    /// ground or through a jump, at `Setting::SprintPace` of its pace
    pub sprint_ms: u16,
    /// The share of its pace by its keys that it keeps through what it does, a
    /// blow or a skill (`KeyBits::keeps`): whole while it does none
    pub keeps: f32,
    /// Whether it is at what no one sprints through, or riding
    /// (`KeyBits::halts`): a sprint ends, and a dash runs on into none
    pub halts: bool,
    /// The momentum of what it rides ([`common::mount`]), which carries it on
    /// whatever way it holds: ahead pushes, back brakes. None where it goes at
    /// its pace by its keys alone
    pub momentum: Option<Momentum>,
    /// The speed it carries, read only with a momentum
    pub carry: Carry,
    /// What it goes by off a mount that a bouncer throws it off; none where it
    /// rides none such
    pub afoot: Option<Afoot>,
    /// The settings in force, the same on the server and every client:
    /// the paces an admin may change (`common::settings::Subject::Travel`)
    pub settings: Settings,
}

impl MovementInput {
    /// Has it off its horse, if it rides one.
    fn dismount(&mut self) {
        if let Some(Afoot { pace, turn_pace, draft }) = self.afoot.take() {
            *self = MovementInput { pace, turn_pace, draft, frame: None, momentum: None, ..*self };
        }
    }
}

/// What the physics reads of a rider once it is off its horse and on its own
/// two legs, in place of what it reads of the two of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Afoot {
    pub pace: f32,
    pub turn_pace: f32,
    pub draft: f32,
}

impl Afoot {
    /// Those of the actor `typ` names, riding under `status`; none where it
    /// rides nothing a bouncer throws it off.
    pub fn of(typ: Option<&EntityType>, status: Option<&Status>, settings: &Settings) -> Option<Afoot> {
        let afoot = Status { mounted: None, ..*status.filter(|status| status.mounted.is_some_and(|kind| kind.ends(Dismount::Thrown)))? };
        Some(Afoot { pace: afoot.pace(settings), turn_pace: afoot.turn_pace(settings), draft: ActorIdentity::draft_of(typ, Some(&afoot)) })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MovementOutput {
    pub position: Position,
    pub heading: Heading,
    pub since_step_ms: u16,
    pub airtime: Air,
    pub trunk: f32,
    pub sprint_ms: u16,
    /// At rest without a momentum
    pub carry: Carry,
    /// The age of the fall it came down from in this time, the longest of
    /// them, which [`hurt`] reads: less what the ground fell away under it the
    /// way it went, so a flight down a slope lands as softly as it looks, and
    /// none where water or a bouncer took it
    pub fell_ms: u16,
}

/// The levels a step from over `here_floor` onto `next_floor` passes
/// between, for a body that floats at `draft`: each the one it stands at
/// there ([`standing_level`]). None where either has no floor.
fn levels(here_floor: Option<Qrz>, next_floor: Option<Qrz>, draft: f32, map: &Map) -> Option<(i32, i32)> {
    Some((standing_level(here_floor?, draft, map), standing_level(next_floor?, draft, map)))
}

/// How fast the trunk of a body on four legs that stands comes round, in
/// radians a millisecond.
const COMES_ROUND: f32 = 0.5e-3;

/// `angle` as the short way round.
pub fn short_way(angle: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (angle + PI).rem_euclid(TAU) - PI
}

/// The bearing the trunk of a body laid out as `frame` comes to that lay
/// along `trunk`, as it faces `facing` and covers `moved` in `ms`, ahead or
/// backing alike: bent no further than it bends, drawn round by the ground
/// it covers, and coming round of itself. At one speed it comes to the same
/// however the time is sliced. On two legs it is the way it faces.
pub fn trailed(trunk: f32, facing: f32, moved: f32, ms: f32, frame: Option<&Frame>) -> f32 {
    let Some(frame) = frame else { return facing };
    let off = short_way(facing - trunk).clamp(-frame.bends, frame.bends);
    let gone = moved / frame.hips;
    let kept = (-gone).exponential();
    // What it comes round by itself is drawn round with the rest
    let round = COMES_ROUND * ms * if gone > 1e-4 { (1.0 - kept) / gone } else { 1.0 };
    facing - off.signum() * (off.abs() * kept - round).max(0.0)
}

/// How far over the ground under its position a body on four legs stands
/// whose hind legs alone hold it up: nearer, its forelegs are down.
const OVERHANG: f32 = RISE / 4.0;

/// The floor under the hind legs of a body laid out as `frame`, its trunk
/// along `trunk`, and the height it holds them at over the level of `tile`,
/// with its position at `at` over `floor` and its feet at the height `feet`.
/// None but where the ground under its position lies down a drop from
/// theirs: on any other its position is what stands.
#[allow(clippy::too_many_arguments)]
fn hind_ground(tile: Qrz, at: Vec2, floor: Option<Qrz>, feet: f32, frame: &Frame, trunk: f32, draft: f32, map: &Map) -> Option<(Qrz, f32)> {
    let hind = at - world_dir(trunk) * frame.hind();
    let under = map.stood(map.tile_at(tile, Vec3::new(hind.x, feet, hind.y)))?;
    drops(Some(under), floor, draft, map).then(|| (under, support_y_from(tile, hind, under, draft, map)))
}

/// How far a body is to be moved to be clear of rock, on the ground plane:
/// one at `at` from the centre of `tile`, its feet there, that is a circle of
/// `radius` about each of its `rounds` from that. Rock is the outline of a
/// tile that stands a face over the ground the circle is on, or its body, and
/// over its feet; not what stands on a tile. Between two that leave it no
/// room it is moved to be as near the one as the other. It is for the
/// drawing alone: what a body does goes by its position.
pub fn room(tile: Qrz, at: Vec3, rounds: &[Vec2], radius: f32, draft: f32, map: &Map) -> Vec2 {
    let on = |xz: Vec2| map.tile_at(tile, Vec3::new(xz.x, at.y, xz.y));
    let stands = map.stood(on(at.xz()));
    let near = |out: Vec2| {
        rounds
            .iter()
            .flat_map(|&round| {
                let middle = at.xz() + out + round;
                let here = on(middle);
                let floor = higher(map.stood(here), stands);
                // A bent corner reaches in from the tile past the next, which
                // is a face over this one where no two walks lead up to it
                (1..=2).flat_map(move |ring| here.ring(ring).into_iter().map(move |way| (way, ring as i32))).filter_map(move |(beside, ring)| {
                    let rock = map.stood(beside)?;
                    let (from, to) = levels(floor, Some(rock), draft, map)?;
                    let faces = to - from > ring && at.y + FOOTING < (to + 1 - tile.z) as f32 * map.rise();
                    let sides = faces.then(|| map.outline(tile, rock).sides())?;
                    sides
                        .iter()
                        .map(|side| side.from + side.along * (middle - side.from).dot(side.along).clamp(0.0, side.length))
                        .map(|near| (near.distance(middle), near))
                        .min_by(|a, b| a.0.total_cmp(&b.0))
                        .filter(|&(off, _)| off < radius && off > 1e-6)
                        .map(|(off, near)| (off, (middle - near) / off))
                })
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
    };
    let mut out = Vec2::ZERO;
    // Out from one it may come to the next, where two meet
    for _ in 0..4 {
        let Some((off, way)) = near(out) else { break };
        // As far as that takes it clear, or half as far, and half that, while
        // it only comes nearer another
        let nearer = |far: &f32| near(out + way * *far).is_none_or(|(then, _)| then > off + 1e-4);
        let Some(far) = (0..5).map(|halved| (radius - off) / (1 << halved) as f32).find(nearer) else { break };
        out += way * far;
    }
    out
}

/// Whether a body at `position` that the ground holds up stands by its hind
/// legs alone, its position past an edge that is no walk.
pub fn hangs(position: Position, trunk: f32, frame: Option<Frame>, draft: f32, map: &Map) -> bool {
    let frame = frame.filter(|frame| !clings(Some(frame)));
    let (at, feet) = (position.offset.xz(), position.offset.y);
    let floor = map.stood(position.reached(map));
    let ground = floor.map(|floor| support_y_from(position.tile, at, floor, draft, map));
    frame.is_some_and(|frame| held_behind(position.tile, at, floor, ground, feet, &frame, trunk, draft, map).is_some())
}

/// The floor on which its hind legs hold up a body whose feet are at
/// `feet`, its position over `floor` with what would hold that at `ground`:
/// where it is over that, and no more than a level off what they stand on
/// ([`hind_ground`]).
#[allow(clippy::too_many_arguments)]
fn held_behind(tile: Qrz, at: Vec2, floor: Option<Qrz>, ground: Option<f32>, feet: f32, frame: &Frame, trunk: f32, draft: f32, map: &Map) -> Option<Qrz> {
    if ground.is_some_and(|ground| feet <= ground + OVERHANG) {
        return None;
    }
    hind_ground(tile, at, floor, feet, frame, trunk, draft, map).filter(|(_, under)| (feet - under).abs() <= map.rise()).map(|(floor, _)| floor)
}

/// The higher of two floors a body has to do with.
fn higher(a: Option<Qrz>, b: Option<Qrz>) -> Option<Qrz> {
    a.into_iter().chain(b).max_by_key(|floor| floor.z)
}

/// Whether a step from over `from` to over `to` goes down an edge that is no
/// walk, for a body that floats at `draft`.
fn drops(from: Option<Qrz>, to: Option<Qrz>, draft: f32, map: &Map) -> bool {
    match levels(from, to, draft, map) {
        Some((from, to)) => to < from && !walked(from, to),
        None => from.is_some(),
    }
}

/// How high over the level of `tile` feet must stand to step from the tile
/// over `here_floor` into `next`, for a body that floats at `draft`:
/// negative infinity where any may. The edge between the two is judged by
/// [`walked`], each tile's level the one it stands at there
/// ([`standing_level`]): a step up an edge that is no walk is refused from
/// below the height the walker would stand at there, which only one that
/// has left the ground reaches; a step down is never refused, and is a
/// fall. What fills a tile asks for more ([`closed_under`]), and so does a
/// foe's body that has it `shut`: so far over its level. Water never
/// refuses a step: it is waded or swum.
fn entered_from(tile: Qrz, here_floor: Option<Qrz>, next: Qrz, draft: f32, wild: bool, (shut, clear): (&Shut, f32), map: &Map) -> f32 {
    let next_floor = map.stood(next);
    let cliff = levels(here_floor, next_floor, draft, map)
        .filter(|&(here, there)| !walked(here, there) && there > here)
        .map_or(f32::NEG_INFINITY, |(_, there)| (there + 1 - tile.z) as f32 * map.rise());
    let filled = next_floor.filter(|&floor| is_full(map, floor)).map_or(f32::NEG_INFINITY, |floor| closed_under(tile, here_floor, floor, wild, map));
    let held = next_floor.filter(|_| shut.holds(next)).map_or(f32::NEG_INFINITY, |floor| (floor.z + 1 - tile.z) as f32 * map.rise() + clear);
    cliff.max(filled).max(held)
}

/// How high over the level of `tile` feet come from `from` must stand to
/// enter the full tile at `floor`: over everything in it. What is built
/// closes it at any height, but that one that is `wild` goes over a
/// blockade's points. One already in a full tile, come down into it
/// from above, is kept from the next only by what it meets there, or it
/// could never leave.
fn closed_under(tile: Qrz, from: Option<Qrz>, floor: Qrz, wild: bool, map: &Map) -> f32 {
    let cover = map.cover_on(floor);
    let within = from.is_some_and(|from| is_full(map, from));
    if wild && blockaded(map, floor) {
        return if within { f32::NEG_INFINITY } else { (floor.z + 1 - tile.z) as f32 * map.rise() + common::building::BLOCKADE_HEIGHT };
    }
    (0..common::TILE_SLOTS as usize)
        .filter(|&k| cover.content(k).is_solid() && cover.content(k) != common::Content::Spanned)
        .map(|k| match Footprint::of(tile, floor, k, map) {
            None => f32::INFINITY,
            Some(_) if within => f32::NEG_INFINITY,
            Some(stands) => stands.top(tile, map) - FOOTING,
        })
        .fold(f32::NEG_INFINITY, f32::max)
}

/// Whether a step from the tile over `here_floor` into `next` is refused
/// feet `y` over the level of `tile`, the tile its walk is measured from:
/// lower than the step asks ([`entered_from`]).
pub fn is_tile_blocked(tile: Qrz, here_floor: Option<Qrz>, next: Qrz, y: f32, draft: f32, map: &Map) -> bool {
    y < entered_from(tile, here_floor, next, draft, false, (&Shut::NONE, CLEAR_OF), map)
}

/// How high over the level a foe stands on one that clings must come to be
/// over it, in world units: as high as a person.
const OVER_HEAD: f32 = 2.0;

/// How low over that it then hangs, by where it holds the face: its body
/// stands off that and its neck reaches down, and its jaws are at a person's
/// head from there.
pub const HANGS: f32 = 1.0;

/// The height over the level of `tile` one that clings hangs at over a foe on
/// `floor`.
fn hung_y(tile: Qrz, floor: Qrz, map: &Map) -> f32 {
    (floor.z + 1 - tile.z) as f32 * map.rise() + HANGS
}

/// How far one that clings, at `position` on a face with a foe at its foot,
/// has to come down yet to hang over it ([`HANGS`]): until then it bites the
/// air over the foe's head.
pub fn left_to_hang(position: Position, map: &Map) -> Option<f32> {
    let floor = map.stood(position.reached(map))?;
    Some(position.offset.y - hung_y(position.tile, floor, map)).filter(|&left| left > FOOTING)
}

/// How far short of a refused face a walk stops, in world units: a hair, so
/// the position still converts to its own tile and never the refused one. A
/// distance from the face, not per step, so the stop is the same however
/// the time is sliced.
const FACE_MARGIN: f32 = 0.01;

/// How near a face a walk is before the lines short of it may hold it:
/// they lie [`FACE_MARGIN`] off, and further where two meet at a sharp
/// corner.
const FACE_NEAR: f32 = 4.0 * FACE_MARGIN;

/// Faces one walk may meet. A sub-step crosses at most a tile or two,
/// mounted, so a few crossings and slides cover it.
const FACES_PER_WALK: usize = 16;

/// A body through one sub-step, in the frame of `tile`, whose centre is the
/// origin and whose level no height: how it stands as the sub-step begins,
/// and what holds all through it.
struct Walker<'a> {
    tile: Qrz,
    /// Its feet's height
    y: f32,
    air: Air,
    /// It goes round the footprints of what stands
    /// ([`MovementInput::collides`])
    collides: bool,
    /// How it is laid out on four legs, and the bearing its trunk lies along
    frame: Option<Frame>,
    trunk: f32,
    /// What it goes up and down where it [`clings`]
    clings: Option<Climb>,
    /// The floor its hind legs stand on, while they alone hold it up
    /// ([`hangs`])
    hind: Option<Qrz>,
    /// Where the end of it that goes first is from its position: its nose
    /// while it goes the way it faces, and its rear while it backs
    lead: Option<Vec2>,
    draft: f32,
    /// The tiles shut to it ([`MovementInput::shut`])
    shut: Shut,
    settings: &'a Settings,
    map: &'a Map,
    /// What stood about the last tile it was asked of
    about: std::cell::RefCell<Option<(Qrz, std::rc::Rc<[Footprint]>)>>,
    /// How fast what it rides has it going up over the ground, in world units a
    /// millisecond, which it leaves the ground at
    climbs: f32,
    /// The most a ramp adds to how high it jumps, as a share of that
    ramp: f32,
}

/// What a walk came to.
struct Walked {
    /// How far it moved in the ground plane.
    moved: Vec2,
    /// Where a grounded walk left the ground: the milliseconds spent getting
    /// there and the height it left from.
    leaves: Option<(f32, f32)>,
    /// The first whole millisecond at which a body still rising stands over
    /// something that turned it aside.
    clears: i16,
    /// The milliseconds by which one in the air has surely not come down on
    /// anything it passed over.
    aloft: f32,
    /// The milliseconds one that clings spent getting to a face it goes up.
    faces: Option<f32>,
    /// The milliseconds a player on foot spent getting to a bouncer.
    bounces: Option<f32>,
}

/// How far over the ground feet on it come to stand by rounding alone: one
/// that clings and is higher is on a face, down to the last of it.
const ROUNDS: f32 = 1e-4;

/// A face a body that clings is at, in the frame of its walk.
struct Clung {
    /// The side of its tile it stands on, and whether the body goes up it
    side: usize,
    rises: bool,
    /// Where its edge is come over, and how high the body stands there
    over: Vec2,
    top: f32,
}

/// What stands a walker up over the ground: its circle, by its centre and
/// radius.
type Perch = (Vec2, f32);

impl Walker<'_> {
    /// Whether the ground under its position holds it up.
    fn on_foot(&self) -> bool {
        self.air.held_up() && self.hind.is_none()
    }

    /// The floor on which its hind legs hold it up, feet at `feet`, at `at`
    /// over `floor` with its trunk along `trunk` ([`held_behind`]).
    fn held_behind(&self, at: Vec2, floor: Option<Qrz>, feet: f32, trunk: f32) -> Option<Qrz> {
        let frame = self.frame?;
        let ground = floor.map(|floor| support_y_from(self.tile, at, floor, self.draft, self.map));
        held_behind(self.tile, at, floor, ground, feet, &frame, trunk, self.draft, self.map)
    }

    /// How many levels up the bouncer on `floor` throws it: none for what
    /// goes through what stands, and none where there is no bouncer.
    fn bouncer(&self, floor: Option<Qrz>) -> Option<u8> {
        floor.filter(|_| self.collides).and_then(|floor| self.map.cover_on(floor).bouncer())
    }

    /// The middle of a bouncer on `here`.
    fn sprung(&self, here: Qrz) -> Vec2 {
        self.map.convert(here - Qrz { z: here.z, ..self.tile }).xz()
    }

    /// The air a bouncer in `here` throws it into, where its feet, at `at`
    /// over `floor`, stand on one.
    fn bounced(&self, at: Vec2, here: Qrz, floor: Option<Qrz>) -> Option<Air> {
        let levels = self.bouncer(floor).filter(|_| self.on_foot())?;
        (self.sprung(here).distance(at) <= BOUNCER_RADIUS + ROUNDS).then(|| thrown(levels))
    }

    /// Where a bouncer draws one that falls, or is thrown, at `at` over `floor`:
    /// to the middle of the one it is over, so it comes down on it again, and on
    /// its way up to that of one in the next tile too, which it was thrown off a
    /// little aside from. None from over ground that stands higher than the
    /// bouncer, which is what it was thrown to reach.
    fn drawn(&self, at: Vec2, here: Qrz, floor: Option<Qrz>) -> Option<Vec2> {
        let Air::Falling(age) = self.air else { return None };
        let to = |floor: Option<Qrz>| self.bouncer(floor).and(floor).map(|floor| self.sprung(floor));
        to(floor).or_else(|| {
            let beside = qrz::DIRECTIONS.iter().filter(|_| age < 0).filter_map(|&way| {
                let stood = self.map.stood(Qrz { z: here.z, ..here + way });
                to(stood.filter(|stood| floor.is_none_or(|floor| floor.z <= stood.z)))
            });
            beside.min_by(|a, b| a.distance(at).total_cmp(&b.distance(at)))
        })
    }

    /// The tile `here` as it is asked of a column by one on its way up from
    /// a bouncer: from the height it goes up to, and the room a body takes
    /// over that. So a roof it would be thrown into is a wall to it from the
    /// first, which it goes up along, and it is never under one. A jump
    /// meets none (`common::grid::HEADROOM`).
    fn topping(&self, here: Qrz) -> Qrz {
        const BODY: i32 = common::grid::HEADROOM - common::grid::BOUND as i32;
        match self.air {
            Air::Falling(age @ ..0) => Qrz { z: self.tile.z + ((self.y - fall(age as f32, -age as f32)) / self.map.rise()).round() as i32 + BODY, ..here },
            _ => here,
        }
    }

    /// What holds it up at `at` over `floor`, but for a perch: the ground or
    /// the water, and for one that clings the top of a blockade.
    fn support(&self, at: Vec2, floor: Qrz) -> f32 {
        let of = if self.clings.is_some() { clung_y_from } else { support_y_from };
        of(self.tile, at, floor, self.draft, self.map)
    }

    /// How low one that clings comes down a face at `at` in `here` over `floor`:
    /// to what holds it up there, or to hang over a foe that stands there.
    fn lowest(&self, at: Vec2, here: Qrz, floor: Qrz) -> f32 {
        let ground = self.support(at, floor);
        if self.shut.holds(here) { ground.max(hung_y(self.tile, floor, self.map)) } else { ground }
    }

    /// The face one that clings is at, its feet at the height `feet`, at `at`
    /// in `here` over `floor`: the one the way `dir` leads over, where it goes
    /// one, or else the nearest it is part of the way up. None where no face
    /// it takes ([`Climb::by`]) stands over its feet there; one with a foe
    /// on top it goes no further up. From the ground it goes up from where a
    /// walk is held at the face and no sooner, or when it did would hang on
    /// how the time is sliced.
    fn clung(&self, at: Vec2, here: Qrz, floor: Option<Qrz>, feet: f32, dir: Option<Vec2>) -> Option<Clung> {
        let (climb, floor) = self.clings.zip(floor)?;
        let outline = self.map.outline(self.tile, here);
        let leads = dir.map(|dir| outline.exit(at, dir).1);
        let aloft = feet > self.support(at, floor) + ROUNDS;
        let reach = if aloft { FACE_NEAR } else { 1.1 * FACE_MARGIN };
        (0..6)
            .filter_map(|k| {
                let side = outline.side(k);
                let along = (at - side.from).dot(side.along);
                let near = side.from + side.along * along.clamp(0.0, side.length);
                let off = near.distance(at);
                if off > reach || !aloft && leads != Some(k) {
                    return None;
                }
                let (q, r) = side.facing;
                let onto = self.map.stood(Qrz { q: floor.q + q, r: floor.r + r, z: floor.z + 1 })?;
                let up = climb.takes(self.map, floor, onto);
                if !(up || aloft && climb.takes(self.map, onto, floor)) || !is_face(floor, onto, self.draft, self.map) {
                    return None;
                }
                let within = side.length / 2.0;
                let over = side.from + side.along * along.clamp(FACE_NEAR.min(within), (side.length - FACE_NEAR).max(within)) + side.out * FACE_MARGIN;
                let top = self.support(over, onto);
                let rises = leads == Some(k) && up && !self.shut.holds(onto) && !self.shut.passes(onto);
                // The edge it has just come over may stand a hair from where
                // it left it
                let over_it = if aloft { feet < top + OVERHANG } else { rises && feet + FOOTING < top };
                over_it.then_some((leads != Some(k), off, Clung { side: k, rises, over, top }))
            })
            .min_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)))
            .map(|(.., face)| face)
    }

    /// How far its feet have risen `ms` milliseconds into the sub-step.
    fn risen(&self, ms: f32) -> f32 {
        match self.air {
            Air::Grounded | Air::Crouching { .. } | Air::Dashing { .. } | Air::Striding { .. } => 0.0,
            Air::Rising(left) => JUMP_PULL * ms * (left as f32 - ms / 2.0),
            Air::Falling(age) => -fall(age as f32, ms),
            Air::Gliding => -glide_sink(self.settings) * ms,
        }
    }

    /// Its feet's height at `at` over `floor`, `ms` into the sub-step: the
    /// ground's on the ground, its perch's on one, its own where its hind
    /// legs hold it, and in the air what it had come to by the last whole
    /// millisecond, where every call may end.
    fn feet(&self, ms: f32, at: Vec2, floor: Option<Qrz>, perched: bool) -> f32 {
        match floor {
            Some(floor) if self.on_foot() && !perched => self.support(at, floor),
            _ => self.y + self.risen(ms.floor()),
        }
    }

    /// The first whole millisecond at which its feet, rising, stand at
    /// `height`: none where they never do.
    fn clears(&self, height: f32) -> i16 {
        // How much of the way up is left, how much of it past the height,
        // and how long that much takes at its top.
        let (left, past, over) = match self.air {
            Air::Rising(left) => {
                let past = rise(left as f32) - (height - self.y);
                (left, past, rise_time(past))
            }
            Air::Falling(age @ ..0) => {
                let past = -fall(age as f32, -age as f32) - (height - self.y);
                (-age, past, fall_time(past, 0.0))
            }
            _ => return i16::MAX,
        };
        if past >= 0.0 { ((left as f32 - over).ceil() as i16).max(1) } else { i16::MAX }
    }

    /// The milliseconds into the sub-step by which it has surely not come
    /// down on what stands at `height` under it `ms` in, and climbs under it
    /// no faster than `climb` a millisecond. Held up by its hind legs it
    /// comes down on what comes up to it.
    fn above_until(&self, ms: f32, height: f32, climb: f32) -> f32 {
        let gap = self.y + self.risen(ms) - height - if self.hind.is_some() { OVERHANG } else { 0.0 };
        // How fast the two close, and how that gathers speed.
        let (rate, pull) = match self.air {
            _ if self.on_foot() => return f32::INFINITY,
            Air::Grounded | Air::Crouching { .. } | Air::Dashing { .. } | Air::Striding { .. } => (climb, 0.0),
            Air::Rising(left) => (climb - JUMP_PULL * (left as f32 - ms), JUMP_PULL),
            Air::Falling(age) => (climb + GRAVITY * (age as f32 + ms), GRAVITY),
            Air::Gliding => (climb + glide_sink(self.settings), 0.0),
        };
        let root = (rate * rate + 2.0 * pull * gap).sqrt();
        ms + match (gap > 0.0, rate < 0.0) {
            (false, _) => 0.0,
            (true, false) => 2.0 * gap / (rate + root),
            // Parting still, where the other form is a small gap over the
            // difference of two like numbers
            (true, true) => (root - rate) / pull,
        }
    }

    /// How long a jump of `rises` milliseconds rises off ground it was going up,
    /// a ramp's: longer, by as much as that adds to it, up to what its mount
    /// takes of a ramp ([`Momentum::ramp`]).
    fn springs(&self, rises: i16) -> i16 {
        // How high a jump goes is as the square of how long it rises
        let most = rises as f32 * ((1.0 + self.ramp).sqrt() - 1.0);
        rises + (self.climbs / JUMP_PULL).clamp(0.0, most).round() as i16
    }

    /// The air it goes into where the ground ends under it: a fall, which
    /// ends a dash, or the jump it was wound up for, or the stride.
    fn leaving(&self) -> Air {
        match self.air {
            Air::Crouching { rises, .. } => Air::Rising(self.springs(rises)),
            Air::Striding { rises, .. } => Air::Striding { rises, over: true },
            _ => launched(self.climbs),
        }
    }

    /// The air it is in `ms` later, if it comes down on nothing.
    fn aged(&self, ms: i16) -> Air {
        match self.air {
            Air::Crouching { left, rises, .. } if left <= ms => Air::Rising(self.springs(rises)),
            Air::Crouching { left, pace, rises } => Air::Crouching { left: left - ms, pace, rises },
            Air::Rising(left) if left <= ms => Air::Falling(0),
            Air::Rising(left) => Air::Rising(left - ms),
            Air::Falling(age) => Air::Falling(age.saturating_add(ms)),
            Air::Dashing { left, .. } if left <= ms => Air::Grounded,
            Air::Dashing { left, way } => Air::Dashing { left: left - ms, way },
            air => air,
        }
    }

    /// What it may meet in `here` ([`footprints`]): nothing for one that
    /// walks through what stands.
    fn about(&self, here: Qrz) -> std::rc::Rc<[Footprint]> {
        let mut last = self.about.borrow_mut();
        match &*last {
            Some((of, about)) if *of == here => about.clone(),
            _ => {
                let about: std::rc::Rc<[Footprint]> = if self.collides { footprints(self.tile, here, self.map).into() } else { [].into() };
                *last = Some((here, about.clone()));
                about
            }
        }
    }

    /// How the ground over `floor` climbs at `at` the way `ahead` goes, one
    /// the steepest that is walked, a level a tile, and under nought downhill.
    fn grade(&self, at: Vec2, ahead: Vec2, floor: Qrz) -> f32 {
        const REACH: f32 = 0.05;
        let over = |by: f32| self.support(at + ahead * by, floor);
        (over(REACH) - over(-REACH)) / (2.0 * REACH * STEEPEST)
    }

    /// What holds up feet at the height `feet`, at `at` in `here` over
    /// `floor`: the ground or the water ([`support_y_from`]), or the highest
    /// top they are over, with its circle.
    fn footing(&self, at: Vec2, here: Qrz, floor: Option<Qrz>, feet: f32) -> (Option<f32>, Option<Perch>) {
        let ground = floor.map(|floor| self.support(at, floor));
        // Feet no higher than the ground are on top of nothing.
        if !self.collides || ground.is_some_and(|ground| feet <= ground + FOOTING) {
            return (ground, None);
        }
        let about = self.about(here);
        let top = about
            .iter()
            .filter(|stands| stands.centre.distance(at) < stands.radius)
            .map(|stands| (stands.top(self.tile, self.map), stands))
            .filter(|&(top, _)| top <= feet + FOOTING && ground.is_none_or(|ground| top > ground))
            .max_by(|a, b| a.0.total_cmp(&b.0));
        match top {
            Some((top, stands)) => (Some(top), Some((stands.centre, stands.radius))),
            None => (ground, None),
        }
    }

    /// The milliseconds into the sub-step by which it has surely not come
    /// down on anything in a tile over `floor`, at `at` in it `ms` in, going
    /// on at no more than `speed` for no further than `reach`.
    fn aloft(&self, ms: f32, floor: Option<Qrz>, at: Vec2, speed: f32, reach: f32, about: &[Footprint]) -> f32 {
        if self.on_foot() {
            return f32::INFINITY;
        }
        let ground = floor.map_or(f32::INFINITY, |floor| {
            let (height, steepness) = support_from(self.tile, at, floor, self.draft, self.map);
            self.above_until(ms, height, steepness * speed)
        });
        about
            .iter()
            .filter(|stands| stands.centre.distance(at) < stands.radius + reach)
            .map(|stands| stands.top(self.tile, self.map))
            .filter(|top| *top <= self.y + FOOTING)
            .fold(ground, |aloft, top| aloft.min(self.above_until(ms, top, 0.0)))
    }

    /// Its pace over `floor` as a share of full: the tile's ([`pace`]) and
    /// its water's ([`wading`]). A glide passes over what would slow a walk
    /// through it, and one that clings over a blockade.
    fn pace(&self, floor: Option<Qrz>) -> f32 {
        match (self.air, self.hind.or(floor)) {
            (Air::Gliding, _) | (_, None) => 1.0,
            (_, Some(floor)) if self.clings.is_some() && blockaded(self.map, floor) => 1.0,
            (_, Some(floor)) => pace(self.map.cover_on(floor).fullness(), self.settings) * wading(floor, self.draft, self.settings, self.map),
        }
    }

    /// Whether `stands` stands in its way at `at` over `floor`, `ms` in.
    fn bars(&self, stands: &Footprint, ms: f32, at: Vec2, floor: Option<Qrz>, perched: bool) -> bool {
        stands.top(self.tile, self.map) > self.feet(ms, at, floor, perched) + FOOTING
    }

    /// Whether its feet, at `at` over `floor`, stand lower than is `asked`
    /// of them to step over a face ([`entered_from`]) at either of
    /// `moments`, as it comes to the margin and to the face, for between
    /// them it may rise or fall past what is asked.
    fn refused(&self, asked: f32, floor: Option<Qrz>, at: Vec2, moments: [f32; 2], perched: bool) -> bool {
        moments.into_iter().any(|ms| self.feet(ms, at, floor, perched) < asked)
    }

    /// Whether line `n` short of face `k` ([`Faces::lines`]) is of a side a
    /// body at `at` could stand beside, `ms` in: the face's own, or one
    /// round its end over a face there that lets it by, or that it has
    /// just come down over. Between two tiles that both hold it off there
    /// is no side to come to.
    fn bare(&self, faces: &Faces, k: usize, n: usize, at: Vec2, ms: f32, perched: bool) -> bool {
        let beside = (k + [0, 1, 5][n]) % 6;
        n == 0 || !self.refused(faces.asked(beside), faces.floor, at, [ms; 2], perched) || faces.lines(beside)[0].off(at) < -FACE_MARGIN * 1e-2
    }

    /// The first of `faces` that refuses a walk of `run` from `pos`, over
    /// `floor`, along `dir`, `now` milliseconds in at `fast`: how far on, by
    /// which face and line, and how high feet must stand for it. The walk
    /// leaves the tile of `faces` after `to_face`, over `over`. What comes
    /// to them is the point they are led by, and the feet the body's own.
    ///
    /// A refused face is met short of it by the margin square to it,
    /// whatever the angle: a graze stands as far off it as a head-on push,
    /// and a run that would end there or nearer is held there, so a walk
    /// never stands inside the margin however it is sliced, and one of no
    /// reach is held where it stands. The one it would leave over holds it
    /// there at the latest.
    #[allow(clippy::too_many_arguments)]
    fn meets(&self, faces: &Faces, floor: Option<Qrz>, pos: Vec2, dir: Vec2, run: f32, (to_face, over): (f32, usize), (now, fast): (f32, f32), perched: bool) -> Option<(f32, (usize, usize), f32)> {
        let at = pos + faces.lead;
        (0..6)
            .filter_map(|k| {
                let side = &faces.sides[k];
                let toward = dir.dot(side.out);
                if side.off(at) > run.min(to_face) * toward.max(0.0) + FACE_NEAR || faces.asked(k) == f32::NEG_INFINITY {
                    return None;
                }
                let line = faces.lines(k).iter().enumerate();
                let line = line.filter_map(|(n, line)| Some((line.met(at, dir, FACE_MARGIN)?, n))).filter(|&(s, n)| self.bare(faces, k, n, at + dir * s, now + s / fast, perched)).min_by(|a, b| a.0.total_cmp(&b.0));
                let (short, n) = if k == over { line.filter(|line| line.0 <= to_face).unwrap_or((to_face, 0)) } else { line? };
                if short > run.min(to_face) + FACE_MARGIN * 1e-2 {
                    return None;
                }
                let face = (side.off(at) / toward.max(1e-6)).clamp(short, to_face.max(short));
                let asked = faces.asked(k);
                self.refused(asked, floor, pos + dir * short, [now + short / fast, now + face / fast], perched).then_some((short, (k, n), asked))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
    }

    /// Where a walk at `pos` over `floor` stands, and how it goes on, `ms`
    /// in, as the point that comes to `faces` has crossed into their tile
    /// over side `over` of the last: along its `heading`, at whole speed,
    /// sliding along nothing, but for what the two tiles hold it by between
    /// them. It came the way `dir`, along what it had `slid`.
    #[allow(clippy::too_many_arguments)]
    fn goes_on(&self, faces: &Faces, over: usize, floor: Option<Qrz>, mut pos: Vec2, (dir, heading): (Vec2, Vec2), slid: Option<(Side, Vec2)>, ms: f32, perched: bool) -> (Vec2, (Vec2, f32, Option<(Side, Vec2)>)) {
        // Come in beside a wall through its corner, from where that is
        // none, it stands off it as from any.
        for k in (0..6).filter(|&k| k != (over + 3) % 6) {
            let at = pos + faces.lead;
            if faces.sides[k].off(at) >= FACE_NEAR || faces.asked(k) == f32::NEG_INFINITY {
                continue;
            }
            let inside = (0..3).filter(|&n| self.bare(faces, k, n, at, ms, perched)).map(|n| faces.lines(k)[n]).find(|line| line.off(at) < 0.0 && line.holds(at, dir, FACE_MARGIN));
            if let Some(line) = inside.filter(|_| self.refused(faces.asked(k), floor, pos, [ms; 2], perched)) {
                pos += line.out * line.off(at);
            }
        }
        // Slid here along a face that refuses it from the last tile alone,
        // on a heading straight back into that, it goes the way the two
        // leave it: along the line between them, to the face's end.
        let back = faces.sides[(over + 3) % 6];
        let kept = heading.dot(back.along);
        (pos, match slid.is_some_and(|(_, lead)| lead == faces.lead) && heading.dot(back.out) > 0.0 {
            true => (back.along * kept.signum(), kept.abs(), Some((back, faces.lead))),
            false => (heading, 1.0, None),
        })
    }

    /// How far a point `reach` from it the way `heading` goes, at `pos` in
    /// `here` over `floor`, is past a face that refuses it: nothing with the
    /// way there clear.
    fn past(&self, pos: Vec2, heading: Vec2, reach: f32, mut here: Qrz, mut floor: Option<Qrz>) -> f32 {
        let stands = self.hind.or(floor);
        let feet = self.y;
        let mut gone = 0.0;
        for _ in 0..FACES_PER_WALK {
            let outline = self.map.outline(self.tile, here);
            let (far, over) = outline.exit(pos + heading * gone, heading);
            gone += far;
            if gone >= reach {
                return 0.0;
            }
            let (q, r) = outline.side(over).facing;
            let next = here + Qrz { q, r, z: 0 };
            if feet < entered_from(self.tile, higher(floor, stands), next, self.draft, !self.collides, (&self.shut, self.clears_foes()), self.map) {
                return reach - gone;
            }
            (here, floor) = (next, self.map.stood(next));
        }
        0.0
    }

    /// How high over the level of a foe's tile its feet pass over the foe.
    fn clears_foes(&self) -> f32 {
        if self.clings.is_some() { OVER_HEAD } else { CLEAR_OF }
    }

    /// Whether the ground at `at` over `floor` lies under its perch.
    fn above(&self, at: Vec2, floor: Option<Qrz>) -> bool {
        floor.is_none_or(|floor| support_y_from(self.tile, at, floor, self.draft, self.map) < self.y - FOOTING)
    }

    /// A walk of `ms` milliseconds along the unit `heading` at `speed`, in
    /// world units a millisecond, from `from` in `here`, whose floor is
    /// `floor`. The walk crosses the faces that ask no more than its feet
    /// have ([`Walker::refused`]) and slides along the ones that refuse it,
    /// [`FACE_MARGIN`] off: against a face only the heading's component along
    /// it is kept, so a graze keeps most of its speed, a head-on push stands,
    /// as does a slide run into the corner of two refused faces, and past the
    /// face's end the heading resumes. It is held by every refused face it
    /// presses into and stands at the margin of, not by the one its heading
    /// comes to first, or where a wall ends would hang on where a call
    /// began. What stands in its way it goes round on its circle,
    /// to the face it meets there, and is held at that one as at any. Each
    /// tile is crossed at its own pace ([`Walker::pace`]), read at the face,
    /// so a slow tile spends the time over the part of the walk inside it
    /// and the same however the walk is sliced. The faces are read with the
    /// tiles taken relative to the walker's, so the geometry is exact
    /// however far out it is; only the lookups name the tiles themselves.
    ///
    /// A grounded walk leaves the ground where it first passes down an edge
    /// that is no walk ([`walked`]), each tile's level the one it stands at
    /// there, or off the edge of what it stands on top of. The walk carries
    /// on past it.
    ///
    /// One that clings goes no further than the face it goes up
    /// ([`Walker::clung`]), whose height is the way on from there, and a
    /// player on foot no further than a bouncer, which throws it
    /// ([`Walker::bounced`]).
    ///
    /// A tile's faces are its outline's, bent where a cliff goes by
    /// (`crate::outline`): each holds a walk no further than it runs, and where it ends
    /// a slide leaves it for the heading.
    fn walk(&self, from: Vec2, heading: Vec2, speed: f32, ms: i16, mut here: Qrz, mut floor: Option<Qrz>) -> Walked {
        let (tile, map, whole) = (self.tile, self.map, ms as f32);
        let mut about = self.about(here);
        let mut perch = self.on_foot().then(|| self.footing(from, here, floor, self.y).1).flatten();
        let mut walked = Walked { moved: Vec2::ZERO, leaves: None, clears: i16::MAX, aloft: self.aloft(0.0, floor, from, speed, whole * speed, &about), faces: None, bounces: None };
        let (mut pos, mut left) = (from, whole);
        // Speed along `dir` as a fraction of full: the cosine of the incidence
        // while sliding, so a slide spends `left` faster than it covers ground.
        let (mut dir, mut rate) = (heading, 1.0);
        let mut pace = self.pace(floor);
        let mut faces = Faces::of(self, here, floor, floor);
        // The line short of a refused face the walk slides along,
        // and where of the body it holds, from its position.
        let mut slid: Option<(Side, Vec2)> = None;
        let mut first = self.lead.map(|lead| Faces::led(self, from, floor, lead));
        // The footprint a round ended against, and whether it got anywhere.
        let mut against: Option<Footprint> = None;
        let mut stalled = false;
        for _ in 0..FACES_PER_WALK {
            let now = whole - left;
            let fast = speed * rate * pace;
            let run = left * fast;
            let (to_face, over) = faces.outline.exit(pos, dir);

            let held = self.meets(&faces, floor, pos, dir, run, (to_face, over), (now, fast), perch.is_some());
            let gone = held.map_or(run.min(to_face), |(short, ..)| short);
            // A slide goes no further along its face than the face does.
            let leaves = slid.map(|(line, lead)| line.left(pos + lead, dir)).filter(|&left| left < gone);
            let (held, gone) = leaves.map_or((held, gone), |left| (None, left));
            // The end that goes first comes to faces of its own, and what
            // holds that holds it.
            let led = first.as_ref().and_then(|first| {
                let (to_face, over) = first.outline.exit(pos + first.lead, dir);
                let held = self.meets(first, floor, pos, dir, run, (to_face, over), (now, fast), perch.is_some());
                let (far, face, asked) = held.map_or((to_face, (over, 0), None), |(short, face, asked)| (short, face, Some(asked)));
                (far < gone).then_some((far, face, asked))
            });
            let gone = led.map_or(gone, |(far, ..)| far);

            // The first footprint the run meets before it is held or crosses:
            // the walker goes round it on its circle while the heading presses
            // into it.
            let met = against.take().map(|stands| (0.0, stands)).or_else(|| {
                about
                    .iter()
                    .filter_map(|stands| contact(pos, dir, stands.centre, stands.radius).map(|s| (s, *stands)))
                    .filter(|(s, stands)| *s <= gone && self.bars(stands, now + s / fast, pos + dir * *s, floor, perch.is_some()))
                    .min_by(|a, b| a.0.total_cmp(&b.0))
            });
            // On foot it goes no further than a bouncer.
            let bounces = self.bouncer(floor).filter(|_| self.on_foot()).and_then(|_| contact(pos, dir, self.sprung(here), BOUNCER_RADIUS));
            if let Some(s) = bounces.filter(|&s| s <= met.map_or(gone, |(met, _)| met)) {
                pos += dir * s;
                walked.bounces = Some(now + s / fast);
                break;
            }
            // The face the walk comes to, and where the tile past it is
            // refused, how high feet must stand for it.
            let (face, refused) = if let Some((s, Footprint { centre, radius, .. })) = met {
                if let Some(edge) = perch.and_then(|perch| self.off(perch, pos, dir, floor, s)) {
                    walked.leaves = walked.leaves.or(Some((now + edge / fast, self.y)));
                    perch = None;
                }
                pos += dir * s;
                left -= s / fast;
                walked.clears = walked.clears.min(self.clears(met.map_or(f32::INFINITY, |(_, met)| met.top(tile, map)) - FOOTING));
                let came = slid.take();
                // Head-on it stands.
                let Some(clear) = comes_clear(pos, centre, radius, heading) else { break };
                let now = whole - left;
                let going = speed * pace;
                let when = |at: Vec2| now + rounding(pos, at, centre, radius, heading, going);
                // The round goes to where it comes clear, unless another
                // stands in its way or it meets a face first.
                let stand = about
                    .iter()
                    .filter(|stands| stands.centre != centre)
                    .filter_map(|stands| {
                        let (toward, half) = arc_within(centre, radius, stands.centre, stands.radius)?;
                        into_arc(pos, clear, centre, toward, half).map(|(swept, at)| (swept, at, *stands))
                    })
                    .filter(|(_, at, stands)| self.bars(stands, when(*at), *at, floor, perch.is_some()))
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                let past = |side: &Side| {
                    into_arc(pos, clear, centre, side.out, arc_past(side.off(centre), radius)?).filter(|&(_, at)| {
                        // Round the circle it goes the way the heading does.
                        let round = (at - centre).perp();
                        side.holds(at, round * round.dot(heading).signum(), FACE_MARGIN)
                    })
                };
                let crossed = (0..6)
                    .filter_map(|k| past(&faces.sides[k]).map(|(swept, at)| (swept, at, (k, 0), None)))
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                let held = (0..6)
                    .filter_map(|k| {
                        let side = &faces.sides[k];
                        if side.off(centre) > radius + FACE_NEAR || faces.asked(k) == f32::NEG_INFINITY {
                            return None;
                        }
                        let over = crossed.filter(|crossed| crossed.2.0 == k).map(|(swept, at, ..)| (swept, at, 0));
                        let line = faces.lines(k).iter().enumerate();
                        let line = line.filter_map(|(n, line)| past(line).map(|(swept, at)| (swept, at, n))).filter(|&(_, at, n)| self.bare(&faces, k, n, at, when(at), perch.is_some())).min_by(|a, b| a.0.total_cmp(&b.0));
                        let (swept, at, n) = line.or(over).filter(|short| crossed.is_none_or(|crossed| short.0 <= crossed.0))?;
                        let face = past(side).map_or(at, |face| face.1);
                        let asked = faces.asked(k);
                        self.refused(asked, floor, at, [when(at), when(face)], perch.is_some()).then_some((swept, at, (k, n), Some(asked)))
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                let faced = held.or(crossed).filter(|face| stand.is_none_or(|stand| face.0 <= stand.0));
                let end = match (faced, stand) {
                    (Some((_, at, ..)), _) | (None, Some((_, at, _))) => at,
                    (None, None) => clear,
                };
                let spent = when(end) - now;
                if let Some((centre_on, radius_on)) = perch {
                    let edge = arc_within(centre, radius, centre_on, radius_on)
                        .and_then(|(toward, half)| into_arc(pos, end, centre, -toward, std::f32::consts::PI - half))
                        .map(|(_, at)| (when(at), at))
                        .filter(|&(ms, at)| ms <= whole && self.above(at, floor));
                    if let Some((ms, _)) = edge {
                        walked.leaves = walked.leaves.or(Some((ms, self.y)));
                        perch = None;
                    }
                }
                if spent > left {
                    pos = round(pos, centre, radius, heading, going, left);
                    break;
                }
                pos = end;
                left -= spent;
                first = first.map(|first| Faces::led(self, pos, floor, first.lead));
                (dir, rate) = (heading, 1.0);
                match (faced, stand) {
                    (Some((swept, _, face, refused)), _) => {
                        // Come to along the face that refuses it, it stands in
                        // the corner.
                        if refused.is_some() && came.is_some() && swept <= 0.0 {
                            break;
                        }
                        stalled = false;
                        (face, refused)
                    }
                    (None, Some((swept, _, stands))) => {
                        // It goes on round the next while the heading presses into
                        // that too, and stands in the corner where neither gives way.
                        let corner = stalled && swept <= 0.0;
                        if corner || (stands.centre - pos).dot(heading) <= 0.0 {
                            break;
                        }
                        stalled = swept <= 0.0;
                        against = Some(stands);
                        continue;
                    }
                    (None, None) => {
                        stalled = false;
                        continue;
                    }
                }
            } else {
                if let Some(edge) = perch.and_then(|perch| self.off(perch, pos, dir, floor, gone)) {
                    walked.leaves = walked.leaves.or(Some((now + edge / fast, self.y)));
                    perch = None;
                }
                pos += dir * gone;
                left -= gone / fast;
                if let Some((_, face, asked)) = led {
                    let Some(ahead) = &first else { break };
                    let Some(asked) = asked else {
                        let next = ahead.next(face.0);
                        let ahead = Faces { lead: ahead.lead, ..Faces::of(self, next, map.stood(next), floor) };
                        (pos, (dir, rate, slid)) = self.goes_on(&ahead, face.0, floor, pos, (dir, heading), slid, whole - left, perch.is_some());
                        first = Some(ahead);
                        continue;
                    };
                    walked.clears = walked.clears.min(self.clears(asked));
                    let line = ahead.lines(face.0)[face.1];
                    let Some(slide) = slide(line, heading, slid) else { break };
                    (dir, rate, slid) = (slide, heading.dot(slide), Some((line, ahead.lead)));
                    continue;
                }
                if leaves.is_some() {
                    (dir, rate, slid) = (heading, 1.0, None);
                    continue;
                }
                if held.is_none() && run <= to_face {
                    break;
                }
                (held.map_or((over, 0), |(_, face, _)| face), held.map(|(.., asked)| asked))
            };
            let Some(asked) = refused else {
                let next = faces.next(face.0);
                let next_floor = map.stood(next);
                let down = if self.clings.is_some() {
                    floor.zip(next_floor).is_some_and(|(floor, next)| is_face(floor, next, self.draft, map))
                } else {
                    drops(floor, next_floor, self.draft, map)
                };
                if self.on_foot() && perch.is_none() && walked.leaves.is_none() && down {
                    walked.leaves = floor.map(|floor| (whole - left, self.support(pos, floor)));
                }
                faces = Faces::of(self, next, next_floor, next_floor);
                here = next;
                floor = next_floor;
                pace = self.pace(floor);
                about = self.about(here);
                walked.aloft = walked.aloft.min(self.aloft(whole - left, floor, pos, speed, left * speed, &about));
                (pos, (dir, rate, slid)) = self.goes_on(&faces, face.0, floor, pos, (dir, heading), slid, whole - left, perch.is_some());
                continue;
            };
            let up = self.air.grounded().then(|| self.clung(pos, here, floor, self.feet(whole - left, pos, floor, false), Some(heading))).flatten();
            if up.is_some_and(|up| up.rises) {
                walked.faces = Some(whole - left);
                break;
            }
            walked.clears = walked.clears.min(self.clears(asked));
            let line = faces.lines(face.0)[face.1];
            let Some(slide) = slide(line, heading, slid) else { break };
            (dir, rate, slid) = (slide, heading.dot(slide), Some((line, Vec2::ZERO)));
        }
        walked.moved = pos - from;
        walked
    }

    /// Where along `dir`, within `s` of `at`, it walks off `perch` onto
    /// lower ground over `floor`.
    fn off(&self, (centre, radius): Perch, at: Vec2, dir: Vec2, floor: Option<Qrz>, s: f32) -> Option<f32> {
        let edge = way_out(at, dir, centre, radius);
        (edge <= s && self.above(at + dir * edge, floor)).then_some(edge)
    }
}

/// The way a walk on `heading` slides along `line`, which holds it: none
/// with no way along it, or none but back into the one it came along.
fn slide(line: Side, heading: Vec2, came: Option<(Side, Vec2)>) -> Option<Vec2> {
    let along = line.out.perp();
    let kept = heading.dot(along);
    (kept.abs() >= 1e-6)
        .then(|| along * kept.signum())
        .filter(|slide| came.is_none_or(|(came, _)| slide.dot(came.out) <= 1e-6))
}

/// The faces of a tile as a walk over one floor of it meets them.
struct Faces<'a> {
    walker: &'a Walker<'a>,
    /// How far from the walker's position the point that comes to them is:
    /// nothing, or the end of it that goes first ([`Walker::lead`]).
    lead: Vec2,
    here: Qrz,
    /// The floor a step over them is judged from: the tile's, or where that
    /// is lower, the one that holds the body up, since what its feet would
    /// walk onto refuses no part of it that is out over a drop.
    floor: Option<Qrz>,
    outline: Outline,
    sides: [Side; 6],
    /// What each asks of the walker's feet, once it has been read
    asked: [std::cell::Cell<Option<f32>>; 6],
    /// The lines short of each, once they have been
    lines: [std::cell::OnceCell<[Side; 3]>; 6],
}

impl<'a> Faces<'a> {
    /// Those of the tile `here` over `floor`, met by a body that stands over
    /// `stands`.
    fn of(walker: &'a Walker<'a>, here: Qrz, floor: Option<Qrz>, stands: Option<Qrz>) -> Self {
        let outline = walker.map.outline(walker.tile, here);
        let floor = higher(floor, walker.hind.or(stands));
        Faces { walker, lead: Vec2::ZERO, here, floor, outline, sides: outline.sides(), asked: Default::default(), lines: Default::default() }
    }

    /// Those round the point `lead` from a walker at `pos` over `stands`.
    fn led(walker: &'a Walker<'a>, pos: Vec2, stands: Option<Qrz>, lead: Vec2) -> Self {
        let at = pos + lead;
        let here = walker.map.tile_at(walker.tile, Vec3::new(at.x, walker.y, at.y));
        Faces { lead, ..Faces::of(walker, here, walker.map.stood(here), stands) }
    }

    /// The tile past face `k`.
    fn next(&self, k: usize) -> Qrz {
        let (q, r) = self.sides[k].facing;
        self.here + Qrz { q, r, z: 0 }
    }

    /// How high feet must stand to step over face `k` ([`entered_from`]): over
    /// one its way goes past ([`Shut::keeping`]) at no height.
    fn asked(&self, k: usize) -> f32 {
        let past = self.lead == Vec2::ZERO && self.walker.shut.passes(self.next(k));
        let read = || if past { f32::INFINITY } else { entered_from(self.walker.tile, self.floor, self.next(k), self.walker.draft, !self.walker.collides, (&self.walker.shut, self.walker.clears_foes()), self.walker.map) };
        let asked = self.asked[k].get().unwrap_or_else(read);
        self.asked[k].set(Some(asked));
        asked
    }

    /// The lines a walk is held at short of face `k`: those of the tile
    /// past it, [`FACE_MARGIN`] off its outline, the face's own first,
    /// then those round its ends by the next face and by the one before.
    fn lines(&self, k: usize) -> &[Side; 3] {
        self.lines[k].get_or_init(|| self.walker.map.outline(self.walker.tile, self.next(k)).grown((k + 3) % 6, FACE_MARGIN))
    }
}

/// How far a walker keeps from what it walks round: the half-width of the
/// pill a player's body is, standing.
pub const WALKER_RADIUS: f32 = 0.3;

/// How high a walker's waist stands, in world units: what stands lower is
/// stepped over, and has no footprint and no top.
pub const WAIST: f32 = 0.72;

/// How wide and how tall the solid object in slot `k` of tile `(q, r)`
/// stands, as it is drawn: a tree by its form and growth, a stump by its
/// tree's, a boulder or a stalagmite by its size. None for what is not solid,
/// or names no object from its slot: the second slot a tree spans; nor for a
/// pillar, as tall as its roof is high, which its cover does not say
/// ([`Footprint::of`]).
pub fn solid_extent(cover: common::Cover, q: i32, r: i32, k: usize) -> Option<(f32, f32)> {
    let content = cover.content(k);
    match content {
        common::Content::Pine | common::Content::Deciduous | common::Content::PineStump | common::Content::DeciduousStump => {
            let site = common::SITE_SLOTS.iter().position(|s| s[0] == k)?;
            let sway = common::sway(q, r, site);
            let form = common::cover::tree_form(content, sway.variation)?;
            let scale = common::cover::tree_scale(form.height, sway.growth as f32);
            let stump = matches!(content, common::Content::PineStump | common::Content::DeciduousStump);
            Some((form.trunk * scale, if stump { form.stump } else { form.height } * scale))
        }
        common::Content::Boulder => {
            let scale = common::cover::boulder_scale(common::cover::boulder_growth(cover, q, r, k));
            Some((common::cover::BOULDER_RADIUS * scale, common::cover::BOULDER_HEIGHT * scale))
        }
        common::Content::Stalagmite => {
            let scale = common::cover::drip_scale(common::cover::STALAGMITE_SCALE, common::cover::drip_growth(q, r, k));
            Some((common::cover::STALAGMITE_RADIUS * scale, common::cover::STALAGMITE_HEIGHT * scale))
        }
        _ => None,
    }
}

/// How far feet may be under a top and still be on it, in world units: more
/// than a height rounds by between one tile's frame and the next's.
const FOOTING: f32 = 0.01;

/// Something solid standing on the ground: a circle, wall from the side to
/// feet under its top and ground to feet that come down on it.
#[derive(Clone, Copy, Debug)]
struct Footprint {
    /// Its centre, from the centre of the tile it was read from.
    centre: Vec2,
    /// How far from the centre a walker keeps: as wide as it is drawn and
    /// the walker's own half-width more.
    radius: f32,
    /// The tile it stands on at its centre.
    floor: Qrz,
    height: f32,
}

impl Footprint {
    /// What stands in slot `k` of the tile at `floor`, read from `tile`:
    /// none where [`solid_extent`] names nothing, and a pillar by the air it
    /// stands in.
    fn of(tile: Qrz, floor: Qrz, k: usize, map: &Map) -> Option<Footprint> {
        let cover = map.cover_on(floor);
        let (radius, height) = if cover.content(k) == common::Content::Pillar {
            let air = (map.roof_over(floor)?.above(floor.z) - map.ground_of(floor).above(floor.z)) * map.rise();
            (common::cover::PILLAR_RADIUS * air / common::cover::PILLAR_HEIGHT, air)
        } else {
            solid_extent(cover, floor.q, floor.r, k)?
        };
        let (x, z) = crate::geometry::slot_point(cover, (floor.q, floor.r), k, (tile.q, tile.r));
        Some(Footprint { centre: Vec2::new(x, z), radius: radius + WALKER_RADIUS, floor, height })
    }

    /// How high it stands over the level of `tile`, the tile it was read
    /// from.
    fn top(&self, tile: Qrz, map: &Map) -> f32 {
        surface_y_from(tile, self.centre, self.floor, map) + self.height
    }
}

/// How many rings of tiles round a walker's own hold what it may meet: the
/// largest boulder, on the far side of a tile between, still reaches it.
const FOOTPRINT_RINGS: u32 = 2;

/// The footprints a walker in `about` may meet, read from `tile`: each
/// solid object taller than the waist in `about` and [`FOOTPRINT_RINGS`]
/// round it, and each den's circle taller than the waist that reaches it.
/// What stands is on the tile the walker has to do with in each column
/// ([`Map::stood`]), and a den on the open ground.
fn footprints(tile: Qrz, about: Qrz, map: &Map) -> Vec<Footprint> {
    let mut out = Vec::new();
    let open = map.stood(about).is_some_and(|floor| map.open(floor));
    for solid in map.solids_at(about.q, about.r).into_iter().filter(|s| open && s.height > WAIST) {
        let anchor = Qrz { q: solid.anchor.0, r: solid.anchor.1, z: 0 };
        let centre = map.convert(anchor - Qrz { q: tile.q, r: tile.r, z: 0 }).xz() + solid.offset;
        let under = map.tile_at(tile, Vec3::new(centre.x, 0.0, centre.y));
        let Some(floor) = map.stood(Qrz { z: about.z, ..under }) else { continue };
        out.push(Footprint { centre, radius: solid.radius + WALKER_RADIUS, floor, height: solid.height });
    }
    for at in (0..=FOOTPRINT_RINGS).flat_map(|n| about.ring(n)) {
        let Some(floor) = map.stood(at) else { continue };
        if map.cover_on(floor).is_empty() {
            continue;
        }
        out.extend((0..common::TILE_SLOTS as usize).filter_map(|k| Footprint::of(tile, floor, k, map)).filter(|stands| stands.height > WAIST));
    }
    out
}

/// Where a player at `from`, in the frame of `tile`, turned to `heading`,
/// stands to do `activity` at slot `k` of tile `(q, r)`: on the line
/// through what it works along the heading, as far off as the work
/// reaches past its drawn edge, so the edge, point or fists land on it.
/// None where the spot's tile may not be entered from the player's on
/// foot, as no gather is begun swimming, or a footprint other than what it
/// works stands in the way there.
#[allow(clippy::too_many_arguments)]
pub fn stand_point(
    tile: Qrz,
    from: Vec3,
    heading: Heading,
    (q, r): (i32, i32),
    k: usize,
    activity: common::gathering::Activity,
    map: &Map,
) -> Option<Vec2> {
    let here = map.tile_at(tile, from);
    // What it works stands on the tile it meets in that column.
    let cover = map.stood(Qrz { q, r, z: here.z }).map_or(common::Cover::NONE, |met| map.cover_on(met));
    let (x, z) = crate::geometry::slot_point(cover, (q, r), k, (tile.q, tile.r));
    let target = Vec2::new(x, z);
    let edge = activity.work().and_then(|_| solid_extent(cover, q, r, k)).map_or(0.0, |(radius, _)| radius);
    let stand = target - heading.to_world_dir() * (common::gathering::reach(activity) + edge);

    let at = Qrz { z: here.z, ..map.tile_at(tile, Vec3::new(stand.x, 0.0, stand.y)) };
    if (at.q, at.r) != (here.q, here.r) {
        let floor = map.stood(here);
        if is_tile_blocked(tile, floor, at, from.y, f32::INFINITY, map) {
            return None;
        }
    }
    let start = from.xz();
    let blocked = footprints(tile, here, map).into_iter().chain(footprints(tile, at, map)).any(|stands| {
        stands.centre.distance(target) > 1e-4 && segment_distance(start, stand, stands.centre) < stands.radius - 1e-4
    });
    (!blocked).then_some(stand)
}

/// `position` moved to `stand`, given in its tile's frame, on the ground
/// there, and held on the tile it reaches.
pub fn stepped(position: Position, stand: Vec2, map: &Map) -> Position {
    let here = map.tile_at(position.tile, Vec3::new(stand.x, 0.0, stand.y));
    let y = map.stood(here).map_or(position.offset.y, |floor| surface_y_from(position.tile, stand, floor, map));
    let mut stepped = Position { tile: position.tile, offset: Vec3::new(stand.x, y, stand.y) };
    stepped.rebase(stepped.reached(map), map);
    stepped
}

/// How near the segment from `a` to `b` comes to `p`.
fn segment_distance(a: Vec2, b: Vec2, p: Vec2) -> f32 {
    let ab = b - a;
    let s = if ab.length_squared() > 0.0 { ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) } else { 0.0 };
    (a + ab * s).distance(p)
}

/// The unit `(x, y)` `turn` radians round from east.
fn turned(turn: f32) -> Vec2 {
    Vec2::new(turn.cosine(), turn.sine())
}

/// How far along the unit `dir` a walker at `pos` meets the circle of
/// `radius` about `centre`: none where it moves off or along it, none where
/// the line misses it, and at once where it already stands on it, as near as
/// a point is held, or in it, moving inward.
fn contact(pos: Vec2, dir: Vec2, centre: Vec2, radius: f32) -> Option<f32> {
    let m = pos - centre;
    let b = m.dot(dir);
    if b >= -1e-6 {
        return None;
    }
    let c = m.length_squared() - radius * radius;
    if c <= 1e-5 {
        return Some(0.0);
    }
    let disc = b * b - c;
    if disc < 0.0 {
        return None;
    }
    Some((-b - disc.sqrt()).max(0.0))
}

/// How far along the unit `dir` a walker at `pos`, in the circle of `radius`
/// about `centre`, comes out of it.
fn way_out(pos: Vec2, dir: Vec2, centre: Vec2, radius: f32) -> f32 {
    let m = pos - centre;
    let b = m.dot(dir);
    ((b * b - m.length_squared() + radius * radius).max(0.0).sqrt() - b).max(0.0)
}

/// The angle from `a` round to `b`, exact where `Vec2::angle_to` is
/// approximate: a walk pressed almost head-on into a circle multiplies the
/// error in its bearing as it comes round.
fn angle(a: Vec2, b: Vec2) -> f32 {
    a.perp_dot(b).angle(a.dot(b))
}

/// Where a walker at `pos` on the circle of `radius` about `centre`, pressed
/// into it along the unit `heading`, comes clear of it: where the heading
/// turns along the circle, going round it with the heading's part along it.
/// None head-on, where it stands.
fn comes_clear(pos: Vec2, centre: Vec2, radius: f32, heading: Vec2) -> Option<Vec2> {
    let m = pos - centre;
    if m.dot(heading) >= 0.0 {
        return Some(pos);
    }
    let across = heading.perp();
    let side = m.dot(across);
    (side.abs() > 1e-6 * radius).then(|| centre + across * side.signum() * radius)
}

/// Where a walker at `pos` on the circle of `radius` about `centre`, pressed
/// into it along the unit `heading`, is after `ms` milliseconds of going
/// round it at `speed`, before it comes clear.
///
/// Solved, not stepped: with β the heading's bearing less the walker's
/// about the centre, dβ/dt = −speed·sin β / radius, whose solution
/// tan(β/2) = tan(β₀/2)·e^(−speed·t/radius) splits into any two walks
/// as it does into one, so the result is the same however the time is
/// sliced.
fn round(pos: Vec2, centre: Vec2, radius: f32, heading: Vec2, speed: f32, ms: f32) -> Vec2 {
    let half = (angle(pos - centre, heading) / 2.0).tangent();
    let beta = 2.0 * (half * (-speed * ms / radius).exponential()).arctangent();
    centre + turned(-beta).rotate(heading) * radius
}

/// The milliseconds [`round`] takes from `pos` to `at` on the same circle,
/// by the same solution.
fn rounding(pos: Vec2, at: Vec2, centre: Vec2, radius: f32, heading: Vec2, speed: f32) -> f32 {
    let half = |p: Vec2| (angle(p - centre, heading) / 2.0).tangent().abs();
    ((half(pos) / half(at)).logarithm() * radius / speed).max(0.0)
}

/// The arc of the circle of `radius` about `centre` that lies in the circle
/// of `other_radius` about `other`: the way to its middle, and half its
/// angle. None where the two do not cross.
fn arc_within(centre: Vec2, radius: f32, other: Vec2, other_radius: f32) -> Option<(Vec2, f32)> {
    let apart = other - centre;
    let d = apart.length();
    if d >= radius + other_radius || d <= (radius - other_radius).abs() {
        return None;
    }
    Some((apart, ((d * d + radius * radius - other_radius * other_radius) / (2.0 * d * radius)).clamp(-1.0, 1.0).arccosine()))
}

/// Half the angle of the arc of a circle of `radius` that lies past a line
/// `line` from its centre, the way the line faces. None where it stays short
/// of it.
fn arc_past(line: f32, radius: f32) -> Option<f32> {
    (line < radius).then(|| (line / radius).max(-1.0).arccosine())
}

/// Where a round from `pos` to `to` about `centre` first comes into the arc
/// `half` an angle either side of the way `toward`: the angle swept to there
/// and the point. At once where it is in it already and going further in,
/// none where it keeps clear or comes out.
fn into_arc(pos: Vec2, to: Vec2, centre: Vec2, toward: Vec2, half: f32) -> Option<(f32, Vec2)> {
    let m = pos - centre;
    let sweep = angle(m, to - centre);
    // How far round the walker stands past the arc's middle, the way it goes.
    let past = angle(toward, m) * sweep.signum();
    let swept = if past >= 0.0 { std::f32::consts::TAU - half - past } else { (-half - past).max(0.0) };
    (swept < sweep.abs()).then(|| (swept, if swept > 0.0 { centre + turned(swept * sweep.signum()).rotate(m) } else { pos }))
}

/// Whether snow lies on the tile under `position`, where it lies over the level
/// `snow` ([`crate::weather::snow_level`]): none on water, nor under rock.
pub fn snowy(position: Position, snow: i32, map: &Map) -> bool {
    map.stood(position.reached(map)).is_some_and(|floor| floor.z > snow && map.water_over(floor).is_none() && !map.under_rock(floor))
}

/// Has a rider off its mount where a piece of its input has left it as ends the
/// ride, `out`, with snow over the level `snow`. The server asks it of each
/// piece it runs, and the client of the same as it replays.
pub fn settle(status: &mut Status, out: &MovementOutput, snow: i32, map: &Map) {
    if status.mounted.is_none() {
        return;
    }
    if out.airtime.thrown() {
        status.dismount(Dismount::Thrown);
    } else if out.airtime.held_up() {
        status.dismount(Dismount::Grounded { snow: snowy(out.position, snow, map) });
    }
}

/// Runs one piece of a player's input, `dt` milliseconds of it, and moves
/// its position onto the tile it comes to. The server runs a piece to each
/// message, and the client the same pieces again as it replays: the same
/// sums in the same order, from the same tile, so the two come to the same
/// place to the bit. A player moved otherwise, or its time run in other
/// pieces, comes to a place that rounds apart, and over an edge a
/// millisecond apart where the two fall either side of one.
pub fn advance(input: MovementInput, dt: u16, map: &Map) -> MovementOutput {
    let mut out = calculate_movement(input, dt as i16, map);
    let tile = out.position.reached(map);
    out.position.rebase(tile, map);
    out
}

/// Advance `input` by `dt0` milliseconds in sub-steps of at most
/// [`PHYSICS_TIMESTEP_MS`]. The tile stays `input.position.tile`; the offset
/// may leave it, and the caller re-bases when the world position crosses
/// into another tile. A held turn key steps the heading when the turn clock
/// fills, and the walk is split there, so the part before a step runs on
/// the old heading and the part after on the new whatever the partition.
/// Everything runs in the tile's frame — its centre the origin, the offset
/// the position, neighbours and heights as tile differences — so the
/// result is the same however far out the tile is: a world vector would
/// keep only float steps there, and a tick's step is smaller than one.
pub fn calculate_movement(mut input: MovementInput, mut dt0: i16, map: &Map) -> MovementOutput {
    let settings = input.settings;
    let tile = input.position.tile;
    let mut offset = input.position.offset;
    let mut heading = input.heading;
    let mut since_step_ms = input.since_step_ms;
    let mut sprint_ms = input.sprint_ms;
    let mut carry = input.carry;
    let mut fell_ms = 0;
    let clings = input.frame.filter(|frame| clings(Some(frame))).map(|frame| Climb::BOUND.by(Some(&frame), 0.0));
    let mut frame = input.frame.filter(|_| clings.is_none());
    let mut walker = Walker {
        tile,
        y: offset.y,
        air: input.airtime,
        collides: input.collides,
        frame,
        trunk: input.trunk,
        clings,
        hind: None,
        lead: None,
        draft: input.draft,
        shut: input.shut,
        settings: &settings,
        map,
        about: default(),
        climbs: 0.0,
        ramp: input.momentum.map_or(0.0, Momentum::ramp),
    };

    // How fast one that carries so much goes up over the ground
    let run = input.movement_speed * input.pace;
    let rises = |carry: Carry| carry.climbs() * STEEPEST * run;

    while dt0 > 0 {
        let stood = walker.air == Air::Grounded;
        // It goes up from a bouncer without its horse.
        if walker.air.thrown() && input.afoot.is_some() {
            input.dismount();
            (frame, walker.frame, walker.draft) = (None, None, input.draft);
        }
        let mut dt = dt0.min(PHYSICS_TIMESTEP_MS);
        let gliding = walker.air == Air::Gliding;
        let dashing = matches!(walker.air, Air::Dashing { .. });
        sprint_ms = match input.course {
            _ if dashing => SPRINT_LAPSE_MS,
            _ if gliding || input.halts => 0,
            Some(_) if sprint_ms > 0 => SPRINT_LAPSE_MS,
            _ => sprint_ms,
        };
        let turns = match input.course {
            _ if gliding => input.settings.share(Kind::Glider.ride().turn),
            Some(course) if course.aback() => input.settings.share(Setting::BackTurn),
            _ => 1.0,
        };
        let interval = turn_interval_ms(input.turn_pace * turns);
        if let (true, Some(interval)) = (input.turn != 0, interval) {
            if since_step_ms >= interval {
                heading = heading.turned(input.turn as i32);
                since_step_ms = 0;
                if let Some(momentum) = input.momentum.filter(|_| walker.air.held_up()) {
                    carry = carry.carves(momentum);
                }
            }
            dt = dt.min((interval - since_step_ms) as i16);
        }
        // The ascent starts on the millisecond the crouch ends, and the
        // descent on the one the ascent does, a throw's too; a dash ends on
        // its last.
        match walker.air {
            Air::Rising(left) | Air::Crouching { left, .. } | Air::Dashing { left, .. } => dt = dt.min(left.max(1)),
            Air::Falling(age @ ..0) => dt = dt.min(-age),
            _ => {}
        }
        let from = offset.xz();
        let here = map.tile_at(tile, offset);
        let floor = map.stood(here);

        // Over nothing, or more than a level above what holds it up, a
        // grounded entity starts to fall. The ground is the surface, never
        // the tile's level: on a slope the surface stands well above it in
        // the uphill part of a tile, and a level test read there falls
        // every few ticks.
        walker.hind = if walker.air.held_up() { walker.held_behind(from, floor, walker.y, walker.trunk) } else { None };
        // Stretched over a gap its feet are as on a floor there at their height
        let strides = match walker.air {
            Air::Striding { rises, over: true } => Some(rises as f32 / 1000.0),
            _ => None,
        };
        if strides.is_some() {
            walker.hind = Some(Qrz { z: tile.z + (walker.y / map.rise()).round() as i32 - 1, ..here });
        }
        // On a face its way is up or down that, and so is the ground it covers
        let speed = input.movement_speed * input.pace * input.course.map_or(0.0, |course| course_pace(course, &input.settings));
        let way = input.course.filter(|_| speed > 0.0).map(|course| course.along(heading).to_world_dir());
        if let Some((face, ground)) = walker.air.grounded().then(|| walker.clung(from, here, floor, walker.y, way)).flatten().zip(floor.map(|floor| walker.lowest(from, here, floor))) {
            let leads = way.map(|way| map.outline(tile, here).exit(from, way).1 == face.side);
            let left = match leads {
                Some(true) if face.rises => (face.top - walker.y).max(0.0),
                Some(false) if walker.y > ground => walker.y - ground,
                _ => f32::INFINITY,
            };
            let ends = (left / speed).ceil().max(1.0);
            let comes = ends <= dt as f32;
            if comes {
                dt = ends as i16;
            }
            match (left.is_finite(), comes, leads) {
                (true, true, Some(true)) => (offset, walker.y) = (Vec3::new(face.over.x, face.top, face.over.y), face.top),
                (true, true, _) => walker.y = ground,
                (true, false, Some(up)) => walker.y += if up { speed } else { -speed } * dt as f32,
                _ => {}
            }
            dt0 -= dt;
            since_step_ms = since_step_ms.saturating_add(dt as u16).min(TURN_RESTED_MS);
            (offset.y, walker.trunk) = (walker.y, heading.radians());
            continue;
        }
        if walker.on_foot() {
            match walker.footing(from, here, floor, walker.y).0 {
                None => walker.air = walker.leaving(),
                Some(ground) if walker.y > ground + map.rise() => walker.air = walker.leaving(),
                Some(ground) => walker.y = ground,
            }
        }
        if let Some(air) = walker.bounced(from, here, floor) {
            walker.air = air;
            // Off its horse it goes on from this same moment as one afoot
            if input.afoot.is_some() {
                continue;
            }
        }

        // A carried speed holds for a beat, then the ground under it is asked
        // again, and how much of a millisecond's way is open to it.
        if let Some(momentum) = input.momentum {
            if carry.holds_ms() == 0 {
                carry = match floor.filter(|_| walker.air.held_up()) {
                    Some(floor) => {
                        let way = match input.course {
                            None => mount::Way::Coasts,
                            Some(course) if course.aback() => mount::Way::Brakes,
                            Some(_) => mount::Way::Pushes,
                        };
                        let ahead = heading.to_world_dir();
                        let clear = walker.walk(from, ahead, input.movement_speed, 1, walker.topping(here), Some(floor)).moved.dot(ahead) / input.movement_speed;
                        let grade = mount::counted(walker.grade(from, ahead, floor));
                        if walker.air == Air::Grounded && carry.lifts(grade) {
                            walker.air = launched(rises(carry));
                            carry.flies()
                        } else {
                            carry.beats(momentum, grade, mount::counted(clear), way)
                        }
                    }
                    None => carry.flies(),
                };
            }
            walker.climbs = rises(carry);
            dt = dt.min(carry.holds_ms() as i16);
        }

        // A glide carries its bearer ahead, whatever it holds, and a dash
        // the way it set out, and momentum the way it faces.
        let carried = match walker.air {
            Air::Gliding => Some((heading, input.settings.share(Kind::Glider.ride().pace))),
            Air::Dashing { way, .. } => Some((way, input.pace * input.settings.share(Setting::DashPace))),
            _ => input.momentum.map(|_| (heading, input.pace * carry.pace())),
        };
        let course = input.course.unwrap_or(Course::AHEAD);
        let sprint = if sprint_ms > 0 { input.settings.share(Setting::SprintPace) } else { 1.0 };
        let (dir, pace) = carried.unwrap_or_else(|| (course.along(heading), input.pace * course_pace(course, &input.settings) * sprint * input.keeps));
        let onward = dir == heading;
        let kept = match walker.air {
            Air::Crouching { pace, .. } if input.momentum.is_none() => pace as f32 / 100.0,
            _ => 1.0,
        };
        let (mut dir, mut speed) = (dir.to_world_dir(), input.movement_speed * pace * kept);
        let ahead = heading.to_world_dir();
        // With no way held it drifts to the middle of a bouncer under it
        let drawn = if input.course.is_none() && carried.is_none() { walker.drawn(from, here, floor) } else { None };
        let drifts = drawn.map(|middle| middle - from).filter(|way| way.length() > ROUNDS);
        if let Some(way) = drifts {
            let pace = input.movement_speed * DRIFTS;
            let ms = (way.length() / pace).floor().max(1.0);
            dt = dt.min(ms.min(dt as f32) as i16);
            (dir, speed) = (way.normalize(), pace.min(way.length()));
        }
        let mut backs = false;
        walker.lead = None;
        if let Some(frame) = frame {
            let behind = -world_dir(walker.trunk);
            // With its nose in a face it steps back until that is clear,
            // whatever it holds, but its rear into no other: between the two
            // it stands until it is turned.
            let within = if walker.air.held_up() { walker.past(from, ahead, NOSE, here, floor) } else { 0.0 };
            if within > 0.0 {
                let reach = within + FACE_MARGIN;
                let rear = from + behind * frame.rear;
                let held = walker.past(from, behind, frame.rear, here, floor) > 0.0;
                let on = map.tile_at(tile, Vec3::new(rear.x, walker.y, rear.y));
                let room = if held { 0.0 } else { within.min(reach - walker.past(rear, -ahead, reach, on, map.stood(on))) };
                backs = room > 0.0;
                (dir, speed) = (-ahead, if backs { input.movement_speed * input.pace * BACK_PACE } else { 0.0 });
                if speed > 0.0 {
                    dt = dt.min((room / speed).ceil().clamp(1.0, dt as f32) as i16);
                }
            } else if onward {
                walker.lead = Some(ahead * NOSE);
            } else if course.aback() {
                // One turned with its rear into a face backs no further
                walker.lead = Some(behind * frame.rear);
                if walker.past(from, behind, frame.rear, here, floor) > 0.0 {
                    speed = 0.0;
                }
            }
        }
        let step = |dt: i16| match (input.course.is_some() || carried.is_some() || drifts.is_some() || backs) && speed > 0.0 {
            true => walker.walk(from, dir, speed, dt, walker.topping(here), floor),
            false => {
                let under = walker.footing(from, here, floor, walker.y).0;
                Walked { moved: Vec2::ZERO, leaves: None, clears: i16::MAX, aloft: under.map_or(f32::INFINITY, |under| walker.above_until(0.0, under, 0.0)), faces: None, bounces: None }
            }
        };
        let mut walked = step(dt);
        // It steps back off no edge.
        if backs && walked.leaves.is_some() {
            walked = Walked { moved: Vec2::ZERO, leaves: None, ..walked };
        }
        // The sub-step ends on the first whole millisecond that changes how
        // the body moves: past an edge it leaves the ground by, over what
        // turned it aside, at the foot of what it goes up, on a bouncer, or
        // where it may have come down.
        let past = |ms: f32| (ms.ceil() as i16).max(1);
        let ends = walked.leaves.map_or(i16::MAX, |(ms, _)| past(ms)).min(walked.faces.map_or(i16::MAX, past)).min(walked.bounces.map_or(i16::MAX, past)).min(walked.clears).min((walked.aloft as i16).max(1));
        if ends < dt {
            dt = ends;
            walked = step(dt);
        }
        // Where a walk of `ms` has it, over what, and how its trunk lies
        let facing = heading.radians();
        let come = |walked: &Walked, ms: i16| {
            let at = from + walked.moved;
            let feet = walker.y + walker.risen((ms - 1) as f32);
            let floor = map.stood(map.tile_at(tile, Vec3::new(at.x, feet, at.y)));
            (at, floor, trailed(walker.trunk, facing, walked.moved.length(), ms as f32, frame.as_ref()))
        };
        // The first of the milliseconds up to `dt` at the end of which `has`
        // holds, that holds at the last
        let first = |has: &dyn Fn(i16) -> bool| {
            let (mut before, mut after) = (0, dt);
            while after - before > 1 {
                let ms = (before + after) / 2;
                if has(ms) { after = ms } else { before = ms }
            }
            after
        };
        // It leaves the ground by its hind legs, and comes down on them, on
        // a whole millisecond too.
        let mut landed = None;
        if walker.hind.is_some() && strides.is_none() {
            let left = |ms: i16| {
                let (at, floor, trunk) = come(&step(ms), ms);
                let ground = floor.map(|floor| support_y_from(tile, at, floor, input.draft, map));
                ground.is_none_or(|ground| walker.y > ground + OVERHANG) && walker.held_behind(at, floor, walker.y, trunk).is_none()
            };
            if left(dt) {
                dt = first(&left);
                walked = step(dt);
            }
        } else if let (Some(frame), Air::Falling(0..) | Air::Gliding) = (frame, walker.air) {
            let down = |ms: i16| {
                let (at, floor, trunk) = come(&step(ms), ms);
                let y = walker.y + walker.risen(ms as f32);
                let ground = floor.map(|floor| support_y_from(tile, at, floor, input.draft, map));
                hind_ground(tile, at, floor, walker.y, &frame, trunk, input.draft, map)
                    .map(|(_, under)| under)
                    .filter(|&under| y <= under && ground.is_none_or(|ground| under > ground + OVERHANG))
            };
            if down(dt).is_some() {
                let ms = first(&|ms| down(ms).is_some());
                // Come into from beside, that is rock and no ground
                landed = down(ms).filter(|under| walker.y + walker.risen((ms - 1) as f32) > under - FOOTING);
                if landed.is_some() {
                    dt = ms;
                    walked = step(dt);
                }
            }
        }
        let (_, over, trunk) = come(&walked, dt);
        dt0 -= dt;
        if let Some(momentum) = input.momentum {
            carry = carry.after(momentum, dt as u8);
        }
        since_step_ms = since_step_ms.saturating_add(dt as u16).min(TURN_RESTED_MS);
        if input.course.is_none() && !dashing {
            sprint_ms = sprint_ms.saturating_sub(dt as u16);
        }
        offset.x += walked.moved.x;
        offset.z += walked.moved.y;

        // In the air nothing it is over holds it up until its feet come down
        // to it, asked with those of the millisecond before, which a top must
        // be under to be come down on.
        let was = walker.y + walker.risen((dt - 1) as f32);
        let here = map.tile_at(tile, Vec3 { y: was, ..offset });
        let ground = walker.footing(offset.xz(), here, over, was).0;
        let y = walker.y + walker.risen(dt as f32) + strides.map_or(0.0, |rises| rises * walked.moved.length());
        let stays = |feet: f32| {
            let held = !matches!(walker.air, Air::Striding { .. }) && (walker.held_behind(offset.xz(), over, feet, trunk).is_some() || walker.clung(offset.xz(), here, over, feet, None).is_some());
            if held { walker.aged(dt) } else { walker.leaving() }
        };
        // It comes down across a gap where its feet meet the ground there: what
        // lies under it in between is further down than a walk
        let across = strides.is_some() && ground.is_some_and(|ground| y < ground + map.rise() / 2.0);
        let flew = walker.air;
        (walker.y, walker.air) = match (walked.leaves, ground) {
            (_, Some(ground)) if across => (ground, Air::Grounded),
            _ if strides.is_some() => (y, walker.air),
            (Some((_, edge)), _) => (edge, stays(edge)),
            (None, Some(ground)) if walker.on_foot() || walker.hind.is_some() && y <= ground + OVERHANG => (ground, walker.aged(dt)),
            _ if walker.hind.is_some() => (y, stays(y)),
            // Thrown, it is lifted by ground that comes up to it, and comes
            // down on none before its top.
            (None, Some(ground)) if y <= ground => (ground, if walker.air.thrown() { walker.aged(dt) } else { Air::Grounded }),
            _ => landed.map_or((y, walker.aged(dt)), |under| (under, Air::Grounded)),
        };
        (offset.y, walker.trunk) = (walker.y, trunk);
        if let (Air::Falling(age @ 0..), Air::Grounded) = (flew, walker.air) {
            let caught = over.is_some_and(|floor| floats(floor, walker.draft, map)) || walker.bounced(offset.xz(), here, over).is_some();
            if !caught {
                let way = walked.moved / dt as f32;
                let climbs = over.map_or(0.0, |floor| walker.grade(offset.xz(), way.normalize_or_zero(), floor)) * STEEPEST * way.length();
                fell_ms = fell_ms.max((age as f32 + dt as f32 + climbs.min(0.0) / GRAVITY).max(0.0) as u16);
            }
        }
        if let Some(momentum) = input.momentum {
            match walker.air {
                Air::Falling(_) if stood => carry = carry.slips(momentum),
                Air::Grounded if !flew.held_up() => {
                    let falls = match flew {
                        Air::Falling(age) => GRAVITY * (age as f32 + dt as f32),
                        Air::Rising(left) => -JUMP_PULL * (left - dt) as f32,
                        _ => 0.0,
                    };
                    let grade = over.map_or(0.0, |floor| walker.grade(offset.xz(), heading.to_world_dir(), floor));
                    if run > 0.0 {
                        carry = carry.lands(momentum, mount::counted(grade), mount::counted((falls / run).clamp(-20.0, 20.0)));
                    }
                }
                _ => {}
            }
        }
    }

    MovementOutput {
        position: Position::new(tile, offset),
        heading,
        since_step_ms,
        airtime: walker.air,
        trunk: walker.trunk,
        sprint_ms,
        carry: if input.momentum.is_some() { carry } else { Carry::default() },
        fell_ms,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outline::bent::{bend, drawn};

    /// A hit keeps a player off its glider for as long as a fall that takes half
    /// its health, and no longer.
    #[test]
    fn a_hit_shakes_for_the_fall_that_takes_half() {
        for (safe, deadly) in [(8, 40), (0, 20), (30, 200)] {
            let mut settings = Settings::default();
            settings.set(Setting::SafeFall, safe);
            settings.set(Setting::DeadlyFall, deadly);
            let ms = (shakes(&settings) * 1000.0).round() as u16;
            assert!((hurt(ms, &settings) - 0.5).abs() < 0.01, "{safe} to {deadly}: {ms} ms takes {}", hurt(ms, &settings));
        }
    }
    use crate::components::entity_type::{decorator::Decorator, EntityType};

    /// The game's grid: the surface the feet are held to reads its rise.
    fn create_test_map() -> Map {
        Map::new(qrz::Map::new(common::grid::HEX_RADIUS, RISE))
    }

    fn flat_ground(map: &Map, radius: i32) {
        let ground = EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false });
        for q in -radius..=radius {
            for r in -radius..=radius {
                map.insert(Qrz { q, r, z: 0 }, ground);
            }
        }
    }

    fn walking(heading: Heading, moving: bool) -> MovementInput {
        MovementInput {
            position: Position::at_tile(Qrz { q: 0, r: 0, z: 1 }),
            heading,
            course: moving.then_some(Course::AHEAD),
            turn: 0,
            since_step_ms: TURN_RESTED_MS,
            airtime: Air::Grounded,
            movement_speed: MOVEMENT_SPEED,
            pace: 1.0,
            turn_pace: 1.0,
            collides: true,
            frame: None,
            trunk: heading.radians(),
            draft: f32::INFINITY,
            shut: Shut::NONE,
            sprint_ms: 0,
            keeps: 1.0,
            halts: false,
            momentum: None,
            carry: Carry::default(),
            afoot: None,
            settings: Settings::default(),
        }
    }

    /// Under a roof a walker stays on the cave's floor and walks it, one on
    /// the roof stays on the roof, and the rock where the cave ends is a
    /// wall to the one below and ground to the one above.
    #[test]
    fn a_walker_under_a_roof_walks_the_floor_under_it() {
        let map = create_test_map();
        flat_ground(&map, 3);
        let ground = EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false });
        for q in -3..=3 {
            for r in -3..=3 {
                map.insert(Qrz { q, r, z: 20 }, ground);
                map.insert_under(q, r, common::grid::Floor { ground: common::grid::Ground::level(0), roof: 17.into(), water: None }, ground);
            }
        }
        let below = calculate_movement(walking(Heading::NORTH, true), 400, &map);
        assert_eq!(below.airtime, Air::Grounded);
        assert!(below.position.offset.y.abs() < 1e-4, "left the floor: {:?}", below.position);
        let above = MovementInput { position: Position::at_tile(Qrz { q: 0, r: 0, z: 21 }), ..walking(Heading::NORTH, true) };
        let above = calculate_movement(above, 400, &map);
        assert_eq!(above.airtime, Air::Grounded);
        assert!(above.position.offset.y.abs() < 1e-4, "left the roof: {:?}", above.position);
        assert!((above.position.offset.xz() - below.position.offset.xz()).length() < 1e-4);

        // The cave ends a tile north: nothing there but the rock's top.
        map.remove(Qrz { q: 0, r: -1, z: 0 });
        let stopped = calculate_movement(walking(Heading::NORTH, true), 2000, &map);
        let reached: Qrz = map.convert(stopped.position.offset);
        assert_eq!((reached.q, reached.r), (0, 0), "walked into the rock: {:?}", stopped.position);
        let over = MovementInput { position: Position::at_tile(Qrz { q: 0, r: 0, z: 21 }), ..walking(Heading::NORTH, true) };
        let over = calculate_movement(over, 400, &map);
        let reached: Qrz = map.convert(over.position.offset);
        assert!(reached.r < 0 && over.airtime.grounded(), "stopped on the roof: {:?}", over.position);
    }

    /// A burden slows a walk and never stops it or turns it.
    #[test]
    fn a_burden_slows_a_walk() {
        let map = create_test_map();
        flat_ground(&map, 3);
        let free = calculate_movement(walking(Heading::NORTH, true), 200, &map);
        let slow = MovementInput { pace: Status { burden: true, ..default() }.pace(&Settings::default()), ..walking(Heading::NORTH, true) };
        let slow = calculate_movement(slow, 200, &map);
        let (free, slow) = (free.position.offset.xz(), slow.position.offset.xz());
        assert!(slow.length() > 0.0 && slow.length() < free.length());
        assert!(slow.normalize().dot(free.normalize()) > 0.999);
    }

    /// Flat open ground with `cover` on the tile north of the walker's, and
    /// the point in slot `k` of it from the walker's tile.
    fn wood(cover: common::Cover, k: usize) -> (Map, Vec2) {
        let map = create_test_map();
        flat_ground(&map, 3);
        let north = Qrz { q: 0, r: -1, z: 0 };
        map.insert(north, EntityType::Decorator(Decorator { cover, is_solid: false }));
        let (x, z) = crate::geometry::slot_point(cover, (north.q, north.r), k, (0, 0));
        (map, Vec2::new(x, z))
    }

    /// A walker heading north from `at`, from the walker's tile's centre.
    fn walking_from(at: Vec2) -> MovementInput {
        let mut input = walking(Heading::NORTH, true);
        input.position.offset = Vec3::new(at.x, input.position.offset.y, at.y);
        input
    }

    /// How far a walker keeps from the trunk in site 0 of the tile north.
    fn trunk_keep(cover: common::Cover) -> f32 {
        let north = (0, -1);
        let sway = common::sway(north.0, north.1, 0);
        let form = common::cover::tree_form(cover.content(common::SITE_SLOTS[0][0]), sway.variation).unwrap();
        form.trunk * common::cover::tree_scale(form.height, sway.growth as f32) + WALKER_RADIUS
    }

    /// Straight into a trunk, a walker stands against it, never in it.
    #[test]
    fn a_trunk_stands_a_walk_into_it() {
        let site = common::SITE_SLOTS[0][0];
        let cover = common::Cover::NONE.with(0, common::Content::Pine);
        let (map, trunk) = wood(cover, site);
        let out = calculate_movement(walking_from(trunk + Vec2::new(0.0, 2.0)), 800, &map);
        let d = out.position.offset.xz().distance(trunk);
        assert!((d - trunk_keep(cover)).abs() < 1e-3, "stood {d} from the trunk's centre");
    }

    /// A chop stands the player on its heading's line through the trunk,
    /// as far from the trunk's drawn edge as the axe reaches.
    #[test]
    fn a_chop_stands_the_player_where_the_axe_meets_the_trunk() {
        let site = common::SITE_SLOTS[0][0];
        let cover = common::Cover::NONE.with(0, common::Content::Pine);
        let (map, trunk) = wood(cover, site);
        let from = trunk + Vec2::new(0.4, 2.5);
        let facing = Heading::facing(from, trunk).unwrap();
        let chop = common::gathering::Activity::Work(common::gathering::Work::Chop);
        let stand = stand_point(Qrz { q: 0, r: 0, z: 1 }, Vec3::new(from.x, 0.0, from.y), facing, (0, -1), site, chop, &map).unwrap();
        let (radius, _) = solid_extent(cover, 0, -1, site).unwrap();
        assert!((stand.distance(trunk) - (common::gathering::CHOP_REACH + radius)).abs() < 1e-4);
        let along = (trunk - stand).normalize();
        assert!(along.dot(facing.to_world_dir()) > 0.9999, "the trunk lies straight ahead of the stand");
    }

    /// A stand in a tile the player may not enter is no stand.
    #[test]
    fn a_stand_in_a_full_tile_is_none() {
        let site = common::SITE_SLOTS[0][0];
        let cover = common::Cover::NONE.with(0, common::Content::Pine);
        let (map, trunk) = wood(cover, site);
        let from = trunk + Vec2::new(0.0, 3.0);
        let chop = common::gathering::Activity::Work(common::gathering::Work::Chop);
        let stand = stand_point(Qrz { q: 0, r: 0, z: 1 }, Vec3::new(from.x, 0.0, from.y), Heading::NORTH, (0, -1), site, chop, &map).unwrap();
        let rel = map.convert(Vec3::new(stand.x, 0.0, stand.y));
        let full = common::Cover::NONE.with(0, common::Content::Pine).with(1, common::Content::Pine);
        map.insert(Qrz { q: rel.q, r: rel.r, z: 0 }, EntityType::Decorator(Decorator { cover: full, is_solid: false }));
        if (rel.q, rel.r) != (0, 0) {
            assert_eq!(stand_point(Qrz { q: 0, r: 0, z: 1 }, Vec3::new(from.x, 0.0, from.y), Heading::NORTH, (0, -1), site, chop, &map), None);
        }
    }

    /// Only a player's pill goes round a trunk; anything else walks through.
    #[test]
    fn only_a_pill_goes_round_a_trunk() {
        let site = common::SITE_SLOTS[0][0];
        let (map, trunk) = wood(common::Cover::NONE.with(0, common::Content::Pine), site);
        let input = MovementInput { collides: false, ..walking_from(trunk + Vec2::new(0.0, 2.0)) };
        let out = calculate_movement(input, 800, &map);
        assert!(out.position.offset.z < trunk.y - 0.5, "walked through to {:?}", out.position.offset);
    }

    /// Grazing a trunk, a walker goes round it and on past it, as far out
    /// as it keeps, whatever the slicing.
    #[test]
    fn a_grazing_walk_goes_round_a_trunk() {
        let site = common::SITE_SLOTS[0][0];
        let cover = common::Cover::NONE.with(0, common::Content::Pine);
        let (map, trunk) = wood(cover, site);
        let keep = trunk_keep(cover);
        let input = walking_from(trunk + Vec2::new(keep * 0.5, 2.0));
        let whole = calculate_movement(input, 800, &map);
        let end = whole.position.offset.xz();
        assert!(end.y < trunk.y - 0.3, "the walker got past: {end:?} vs trunk {trunk:?}");
        assert!(end.distance(trunk) >= keep - 1e-3);
        for dt in [7, 50, 125] {
            let (mut sliced, mut out, mut left) = (input, whole, 800);
            while left > 0 {
                let step = dt.min(left);
                out = calculate_movement(sliced, step, &map);
                sliced = carried(sliced, &out);
                left -= step;
            }
            assert!(out.position.offset.distance(whole.position.offset) < 1e-3, "slice {dt}: {:?} vs {:?}", out.position.offset, whole.position.offset);
        }
    }

    /// A den's circle taller than the waist stands a walk into it at the
    /// walker's keep, held by another tile's den in that tile's frame; one
    /// lower is stepped over.
    #[test]
    fn a_dens_tall_circle_stands_a_walk_and_a_low_one_is_stepped_over() {
        let map = create_test_map();
        flat_ground(&map, 3);
        let anchor = (1, -2);
        let home = map.convert(Qrz { q: anchor.0, r: anchor.1, z: 0 }).xz();
        let centre = Vec2::new(0.0, -3.0);
        map.set_solids(anchor, &[(centre - home, 0.8, 2.0)]);
        let out = calculate_movement(walking_from(Vec2::ZERO), 2000, &map);
        let d = out.position.offset.xz().distance(centre);
        assert!((d - (0.8 + WALKER_RADIUS)).abs() < 1e-3, "stood {d} from the circle's centre");

        map.set_solids(anchor, &[(centre - home, 0.8, WAIST * 0.5)]);
        let out = calculate_movement(walking_from(Vec2::ZERO), 2000, &map);
        assert!(out.position.offset.z < centre.y - 0.8, "a low circle stood the walker at {:?}", out.position.offset);
    }

    /// A stump and a boulder lower than the waist are stepped over.
    #[test]
    fn what_stands_below_the_waist_is_stepped_over() {
        let site = common::SITE_SLOTS[0][0];
        let felled = common::gathering::harvest(common::Cover::NONE.with(0, common::Content::Pine), site).unwrap().cover;
        let (map, stump) = wood(felled, site);
        let out = calculate_movement(walking_from(stump + Vec2::new(0.0, 1.0)), 500, &map);
        assert!(out.position.offset.z < stump.y - 0.5, "a stump stood the walker at {:?}", out.position.offset);

        let stone = common::Cover::NONE.with_boulder(0).with_rock(common::Rock::Sandstone);
        assert!(common::cover::BOULDER_HEIGHT * common::cover::boulder_scale(common::cover::boulder_growth(stone, 0, -1, 0)) <= WAIST);
        let (map, boulder) = wood(stone, 0);
        let out = calculate_movement(walking_from(boulder + Vec2::new(0.0, 1.0)), 500, &map);
        assert!(out.position.offset.z < boulder.y - 0.5, "a low boulder stood the walker at {:?}", out.position.offset);
    }

    /// `input` carried on by `out`: position, heading and clock, and afoot
    /// where that has thrown it.
    fn carried(mut input: MovementInput, out: &MovementOutput) -> MovementInput {
        if out.airtime.thrown() {
            input.dismount();
        }
        MovementInput { position: out.position, heading: out.heading, since_step_ms: out.since_step_ms, trunk: out.trunk, sprint_ms: out.sprint_ms, carry: out.carry, ..input }
    }

    #[test]
    fn a_tap_turns_at_once_and_a_held_key_repeats() {
        let map = create_test_map();
        flat_ground(&map, 3);
        let held = MovementInput { turn: 1, ..walking(Heading::NORTH, false) };
        let tap = calculate_movement(held, 1, &map);
        assert_eq!(tap.heading, Heading::NORTH.turned(1), "a rested key steps on the first millisecond");
        let long = calculate_movement(held, TURN_REPEAT_MS as i16 * 2 + 10, &map);
        assert_eq!(long.heading, Heading::NORTH.turned(3), "then once per repeat");
        let left = calculate_movement(MovementInput { turn: -1, ..held }, 1, &map);
        assert_eq!(left.heading, Heading::NORTH.turned(-1));
    }

    #[test]
    fn a_hammered_key_turns_no_faster_than_a_held_one() {
        let map = create_test_map();
        flat_ground(&map, 3);
        let mut input = MovementInput { turn: 1, ..walking(Heading::NORTH, false) };
        let (mut steps, mut elapsed) = (0, 0);
        while elapsed < 800 {
            for turn in [1, 0] {
                let out = calculate_movement(MovementInput { turn, ..input }, 10, &map);
                if out.heading != input.heading { steps += 1; }
                input = carried(input, &out);
                elapsed += 10;
            }
        }
        assert_eq!(steps, 800 / TURN_REPEAT_MS as i32, "one step per repeat of input time");
    }

    /// A turn while walking bends the path at the step, and the bend lands
    /// on the same millisecond however the time is sliced.
    #[test]
    fn turning_while_walking_is_partition_independent() {
        let map = create_test_map();
        flat_ground(&map, 3);
        let input = MovementInput { turn: -1, since_step_ms: 30, ..walking(Heading::from_slot(6), true) };
        let whole = calculate_movement(input, 300, &map);
        assert_ne!(whole.heading, input.heading);
        assert!(whole.position.offset.xz().length() > 0.0);
        for dt in [7, 50, 125] {
            let mut sliced = input;
            let mut out = whole;
            let mut left = 300;
            while left > 0 {
                let step = dt.min(left);
                out = calculate_movement(sliced, step, &map);
                sliced = carried(sliced, &out);
                left -= step;
            }
            assert_eq!(out.heading, whole.heading, "slice {dt}");
            assert_eq!(out.since_step_ms, whole.since_step_ms, "slice {dt}");
            assert!(out.position.offset.distance(whole.position.offset) < 1e-3, "slice {dt}: {:?} vs {:?}", out.position.offset, whole.position.offset);
        }
    }

    /// A slowed actor turns as much slower as it walks: a held key steps
    /// once per repeat at its pace, the first step still at once.
    #[test]
    fn a_slowed_turn_steps_at_its_pace() {
        let map = create_test_map();
        flat_ground(&map, 3);
        let pace = 0.5;
        let interval = turn_interval_ms(pace).unwrap();
        assert!(interval > TURN_REPEAT_MS, "slower than at whole pace");
        let held = MovementInput { turn: 1, turn_pace: pace, ..walking(Heading::NORTH, false) };
        let short = calculate_movement(held, interval as i16, &map);
        assert_eq!(short.heading, Heading::NORTH.turned(1), "one step, the rested one, before a whole interval passes");
        let long = calculate_movement(held, interval as i16 * 2 + 1, &map);
        assert_eq!(long.heading, Heading::NORTH.turned(3), "then once per interval at its pace");
        let whole = calculate_movement(MovementInput { turn_pace: 1.0, ..held }, interval as i16 * 2 + 1, &map);
        assert!(whole.heading.turn_toward(Heading::NORTH).1 > long.heading.turn_toward(Heading::NORTH).1, "at whole pace it turns further");
    }

    /// One backing away comes round faster than one running or standing, and
    /// to the same place however the time is sliced.
    #[test]
    fn one_backing_away_turns_faster() {
        let map = create_test_map();
        flat_ground(&map, 6);
        let holds = |course: Option<Course>| MovementInput { turn: 1, course, ..walking(Heading::NORTH, true) };
        let turns = |course: Option<Course>| calculate_movement(holds(course), 700, &map).heading.turn_toward(Heading::NORTH).1;
        assert!(turns(Some(Course::BACK)) > turns(Some(Course::AHEAD)));
        assert!(turns(Course::of(-1, 1)) > turns(Course::of(0, 1)), "to a side as well");
        assert_eq!(turns(None), turns(Some(Course::AHEAD)), "standing it turns as it runs");
        let whole = calculate_movement(holds(Some(Course::BACK)), 300, &map);
        let mut sliced = holds(Some(Course::BACK));
        for _ in 0..60 {
            sliced = carried(sliced, &calculate_movement(sliced, 5, &map));
        }
        assert_eq!((sliced.heading, sliced.since_step_ms), (whole.heading, whole.since_step_ms));
    }

    /// A root holds the heading as it holds the walk, and the clock keeps
    /// counting, so the first turn once it lifts steps at once.
    #[test]
    fn a_rooted_actor_does_not_turn() {
        let map = create_test_map();
        flat_ground(&map, 3);
        let rooted = Status { root: Some(crate::components::status::Timed { pace: 0.0, remaining: 1.0 }), ..default() }.pace(&Settings::default());
        assert_eq!(turn_interval_ms(rooted), None);
        let input = MovementInput { turn: 1, since_step_ms: 0, pace: rooted, turn_pace: rooted, ..walking(Heading::NORTH, true) };
        let out = calculate_movement(input, 500, &map);
        assert_eq!(out.heading, Heading::NORTH);
        assert_eq!(out.position.offset.xz(), Vec2::ZERO);
        let freed = calculate_movement(MovementInput { pace: 1.0, turn_pace: 1.0, ..carried(input, &out) }, 1, &map);
        assert_eq!(freed.heading, Heading::NORTH.turned(1));
    }

    /// Under a slow the bend still lands on the same millisecond however
    /// the time is sliced.
    #[test]
    fn a_slowed_turn_is_partition_independent() {
        let map = create_test_map();
        flat_ground(&map, 3);
        let input = MovementInput { turn: 1, since_step_ms: 30, pace: 0.7, turn_pace: 0.7, ..walking(Heading::from_slot(6), true) };
        let whole = calculate_movement(input, 500, &map);
        assert_ne!(whole.heading, input.heading);
        for dt in [7, 50, 125] {
            let (mut sliced, mut out, mut left) = (input, whole, 500);
            while left > 0 {
                let step = dt.min(left);
                out = calculate_movement(sliced, step, &map);
                sliced = carried(sliced, &out);
                left -= step;
            }
            assert_eq!(out.heading, whole.heading, "slice {dt}");
            assert_eq!(out.since_step_ms, whole.since_step_ms, "slice {dt}");
            assert!(out.position.offset.distance(whole.position.offset) < 1e-3, "slice {dt}: {:?} vs {:?}", out.position.offset, whole.position.offset);
        }
    }

    #[test]
    fn walking_back_travels_opposite_the_heading_slower_and_keeps_it() {
        let map = create_test_map();
        flat_ground(&map, 3);
        let east = Heading::from_degrees(90.0);
        let forward = calculate_movement(walking(east, true), 100, &map);
        let back = calculate_movement(MovementInput { course: Some(Course::BACK), ..walking(east, true) }, 100, &map);
        assert!(forward.position.offset.xz().dot(back.position.offset.xz()) < 0.0, "{:?} vs {:?}", forward.position.offset, back.position.offset);
        assert!(back.position.offset.xz().length() < forward.position.offset.xz().length(), "backing away is slower than running");
        assert_eq!(back.heading, east);
    }

    #[test]
    fn a_step_to_a_side_keeps_the_heading_and_is_slower_than_ahead() {
        let map = create_test_map();
        flat_ground(&map, 8);
        let north = Heading::NORTH;
        let went = |ahead: i8, right: i8| {
            let out = calculate_movement(MovementInput { course: Course::of(ahead, right), ..walking(north, true) }, 400, &map);
            assert_eq!(out.heading, north);
            out.position.offset.xz()
        };
        let (ahead, right, left, back) = (went(1, 0), went(0, 1), went(0, -1), went(-1, 0));
        assert!(right.x > 0.0 && right.y.abs() < 1e-4 && (right.x + left.x).abs() < 1e-4, "{right:?} {left:?}");
        assert!(ahead.length() > went(1, 1).length() && went(1, 1).length() > right.length() && right.length() > back.length());
        assert!(went(-1, 1).y > 0.0 && went(-1, 1).x > 0.0, "and back to a side both ways at once");
    }

    /// One dashing the way `course` goes, facing north
    fn dashing(course: Option<Course>) -> MovementInput {
        let input = walking(Heading::NORTH, false);
        MovementInput { airtime: dash(Air::Grounded, course, input.heading, &Status::default(), &input.settings), ..input }
    }

    #[test]
    fn a_dash_goes_its_way_whatever_the_keys_and_ends_by_itself() {
        let map = create_test_map();
        flat_ground(&map, 12);
        let settings = Settings::default();
        let time = settings.lasts(Setting::DashTime).as_millis() as i16;
        let right = calculate_movement(dashing(Course::of(0, 1)), time, &map);
        let far = MOVEMENT_SPEED * settings.share(Setting::DashPace) * time as f32;
        assert!((right.position.offset.x - far).abs() < 1e-3 && right.position.offset.z.abs() < 1e-3, "{:?}", right.position);
        assert_eq!((right.heading, right.airtime), (Heading::NORTH, Air::Grounded));
        let against = calculate_movement(MovementInput { course: Course::of(0, -1), ..dashing(Course::of(0, 1)) }, time, &map);
        assert_eq!(against.position, right.position, "the keys turn it nowhere");
        assert!(calculate_movement(dashing(None), time, &map).position.offset.z > 0.0, "with no way to go it gives ground");
        let mounted = Status { mounted: Some(mount::Kind::Horse), ..default() };
        assert_eq!(dash(Air::Grounded, None, Heading::NORTH, &mounted, &settings), Air::Grounded);
        assert_eq!(dash(Air::Falling(3), None, Heading::NORTH, &Status::default(), &settings), Air::Falling(3), "nor off the ground");
    }

    #[test]
    fn a_dash_is_the_same_however_it_is_sliced() {
        let map = create_test_map();
        flat_ground(&map, 12);
        let whole = calculate_movement(MovementInput { course: Some(Course::AHEAD), ..dashing(Course::of(1, 1)) }, 500, &map);
        for slice in [1, 7, 16, 50] {
            let mut input = MovementInput { course: Some(Course::AHEAD), ..dashing(Course::of(1, 1)) };
            let mut left = 500;
            while left > 0 {
                let out = calculate_movement(input, slice.min(left), &map);
                input = MovementInput { airtime: out.airtime, ..carried(input, &out) };
                left -= slice;
            }
            assert!(input.position.offset.distance(whole.position.offset) < 1e-2, "in {slice}s: {:?} {:?}", input.position, whole.position);
            assert_eq!(input.airtime, whole.airtime);
        }
    }

    /// A dash with a way held runs on into a sprint, faster than a run
    /// whichever way it goes and through a jump, which a moment with no way
    /// to go does not end and a longer one, a blow or a glide does.
    #[test]
    fn a_dash_runs_on_into_a_sprint_until_it_stops_or_eases() {
        let map = create_test_map();
        flat_ground(&map, 30);
        let on = |input: MovementInput, ms: i16| MovementInput { airtime: calculate_movement(input, ms, &map).airtime, ..carried(input, &calculate_movement(input, ms, &map)) };
        let time = Settings::default().lasts(Setting::DashTime).as_millis() as i16;
        let went = |input: MovementInput| (calculate_movement(input, 200, &map).position.offset - input.position.offset).xz().length();
        for course in [Course::of(1, 0), Course::of(0, 1), Course::of(1, 1)] {
            let sprinting = on(MovementInput { course, ..dashing(course) }, time);
            let running = MovementInput { sprint_ms: 0, ..sprinting };
            assert!(went(sprinting) > went(running), "{course:?}");
            let halted = MovementInput { halts: true, ..sprinting };
            assert_eq!(calculate_movement(halted, 200, &map).sprint_ms, 0, "a blow ends it");
            assert_eq!(went(halted), went(running), "at once");
            let slowed = |input: MovementInput| MovementInput { keeps: 0.5, ..input };
            assert_eq!(calculate_movement(slowed(sprinting), 200, &map).sprint_ms, SPRINT_LAPSE_MS, "but not of a build that moves through one");
            assert!(went(slowed(running)) < went(slowed(sprinting)) && went(slowed(sprinting)) < went(sprinting), "which goes slower the while");
            assert_eq!(went(MovementInput { keeps: 0.0, ..running }), 0.0, "and no other goes at all");
            let stopped = |ms: i16| MovementInput { course, ..on(MovementInput { course: None, ..sprinting }, ms) };
            assert!(went(stopped(SPRINT_LAPSE_MS as i16 - 1)) > went(running), "fingers change arrows");
            assert_eq!(calculate_movement(stopped(SPRINT_LAPSE_MS as i16), 200, &map).sprint_ms, 0, "and it stops");
            let up = |input: MovementInput| went(MovementInput { airtime: Air::Rising(JUMP_DURATION_MS), ..input });
            assert!(up(sprinting) > up(running), "a jump carries it");
            assert_eq!(calculate_movement(MovementInput { airtime: Air::Gliding, ..sprinting }, 1, &map).sprint_ms, 0, "and a glide does not");
        }
        assert_eq!(calculate_movement(MovementInput { halts: true, ..dashing(Some(Course::AHEAD)) }, time + 1, &map).sprint_ms, 0, "a blow at its end leaves it none");
    }

    /// What is left of a sprint does not depend on how its time is split,
    /// stopping and setting off again.
    #[test]
    fn a_sprint_is_the_same_however_it_is_sliced() {
        let map = create_test_map();
        flat_ground(&map, 30);
        let runs = |slice: i16| {
            let mut input = MovementInput { airtime: Air::Dashing { left: 105, way: Heading::NORTH }, ..walking(Heading::NORTH, false) };
            for (course, mut left) in [(None, 205), (Some(Course::AHEAD), 190), (None, 160), (Some(Course::AHEAD), 90)] {
                input.course = course;
                while left > 0 {
                    let out = calculate_movement(input, slice.min(left), &map);
                    input = MovementInput { airtime: out.airtime, ..carried(input, &out) };
                    left -= slice;
                }
            }
            input
        };
        let whole = runs(i16::MAX);
        for slice in [1, 7, 16, 50] {
            let sliced = runs(slice);
            assert!(sliced.position.offset.distance(whole.position.offset) < 1e-2, "in {slice}s: {:?} {:?}", sliced.position, whole.position);
            assert_eq!(sliced.sprint_ms, whole.sprint_ms);
        }
    }

    /// A foe's body shuts its tile to a walk, a dash and a jump alike: one
    /// goes round it by its sides. One already in there leaves it, and a
    /// friend, to whom nothing is shut, walks through.
    #[test]
    fn a_shut_tile_is_gone_round_and_never_through() {
        let map = create_test_map();
        flat_ground(&map, 14);
        let north = Heading::NORTH;
        let foe = Qrz { q: 0, r: -2, z: 1 };
        let shut = Shut::of(Qrz { q: 0, r: 0, z: 1 }, [foe]);
        let runs = |input: MovementInput| {
            let mut input = input;
            let mut over = Vec::new();
            for _ in 0..100 {
                let out = calculate_movement(input, 10, &map);
                input = MovementInput { airtime: out.airtime, ..carried(input, &out) };
                let at: Qrz = map.convert(input.position.offset);
                over.push((at.q, at.r));
            }
            over
        };
        let within = |over: &[(i32, i32)]| over.contains(&(foe.q, foe.r));
        let jumping = MovementInput { airtime: Air::Rising(JUMP_DURATION_MS), ..walking(north, true) };
        for (input, what) in [(walking(north, true), "a walk"), (jumping, "a jump"), (dashing(Some(Course::AHEAD)), "a dash")] {
            assert!(!within(&runs(MovementInput { shut, ..input })), "{what} into it");
            assert!(within(&runs(MovementInput { course: Some(Course::AHEAD), ..input })), "{what} with it open");
        }
        let aslant = runs(MovementInput { shut, ..walking(north.turned(1), true) });
        assert!(!within(&aslant) && aslant.last().unwrap().1 < foe.r, "round it and on: {:?}", aslant.last());

        let inside = Shut::of(Qrz { q: 0, r: 0, z: 1 }, [Qrz { q: 0, r: 0, z: 1 }]);
        let left = calculate_movement(MovementInput { shut: inside, ..walking(north, true) }, 400, &map);
        assert!((left.position.offset.z + 400.0 * MOVEMENT_SPEED).abs() < 1e-3, "out of one it stands in: {:?}", left.position);

        let gliding = MovementInput { shut, airtime: Air::Gliding, position: Position { offset: Vec3::Y * 6.0, ..Position::at_tile(Qrz { q: 0, r: 0, z: 1 }) }, ..walking(north, true) };
        assert!(within(&runs(gliding)), "a glide goes over it");
    }

    /// An edge its way goes past holds a body's feet however deep it falls away,
    /// and carries them along it as a wall does, while a nose may be out over it;
    /// and the same however the time is sliced.
    #[test]
    fn a_way_is_kept_to_along_its_edge() {
        for deep in [2, 6, 40] {
            let map = create_test_map();
            for tile in (0..=8).flat_map(|far| Qrz::default().ring(far)) {
                map.insert(Qrz { z: if tile.r < 0 { -deep } else { 0 }, ..tile }, EntityType::Decorator(Decorator::default()));
            }
            let start = Qrz { q: 0, r: 0, z: 1 };
            let edge = (-3..=3).map(|q| Qrz { q, r: -1, z: 0 });
            // The row runs on to the south of east, and it goes aslant into that
            let heading = Heading::NORTH.turned(5);
            let keeping = |input: MovementInput| MovementInput { shut: Shut::NONE.keeping(start, edge.clone()), ..input };
            for (input, legs) in [(walking(heading, true), 2), (four_legged(Vec2::ZERO, heading, true), 4)] {
                let input = MovementInput { position: Position::at_tile(start), ..input };
                let fell = carried_on(input, 600, 25, &map, |_| {});
                assert!(fell.position.reached(&map).r < 0, "{legs} legs, {deep} deep: with nothing kept to it goes over");
                let mut nosed = false;
                let ends = [5, 25, 120].map(|slice| {
                    let end = carried_on(keeping(input), 600, slice, &map, |at| {
                        assert!(at.airtime.grounded() && at.position.reached(&map).r >= 0, "{legs} legs, {deep} deep: off at {:?}", at.position);
                        let nose = at.position.offset.xz() + at.heading.to_world_dir() * common::body::NOSE;
                        nosed |= map.tile_at(at.position.tile, Vec3::new(nose.x, 0.0, nose.y)).r < 0;
                    });
                    end.position
                });
                assert!(ends[0].tile.q > 0, "{legs} legs, {deep} deep: along it, to {:?}", ends[0]);
                assert!(ends.iter().all(|end| end.tile == ends[0].tile && end.offset.distance(ends[0].offset) < 1e-2), "{legs} legs, {deep} deep: {ends:?}");
                assert!(legs == 2 || nosed, "{deep} deep: its nose was never out over it");
            }
        }
    }

    #[test]
    fn a_move_travels_along_its_heading() {
        let map = create_test_map();
        flat_ground(&map, 3);
        for slot in 0..crate::components::heading::HEADING_SLOTS {
            let heading = Heading::from_slot(slot);
            let out = calculate_movement(walking(heading, true), 100, &map);
            let travelled = out.position.offset.xz();
            let expected = heading.to_world_dir() * MOVEMENT_SPEED * 100.0;
            assert!(travelled.abs_diff_eq(expected, 1e-4), "slot {slot}: {travelled} vs {expected}");
        }
    }

    #[test]
    fn standing_still_stays_put() {
        let map = create_test_map();
        flat_ground(&map, 3);
        let start = Position::new(Qrz { q: 0, r: 0, z: 1 }, Vec3::new(0.4, 0.0, -0.3));
        let input = MovementInput { position: start, ..walking(Heading::from_slot(5), false) };
        let out = calculate_movement(input, 500, &map);
        assert_eq!(out.position.offset.xz(), start.offset.xz(), "nothing pulls an idle entity anywhere");
    }

    /// The pace never rises with fullness, costs nothing to one tree, and
    /// never falls to nothing: full refuses, it does not stall.
    #[test]
    fn pace_falls_with_fullness_and_never_to_nothing() {
        assert_eq!(pace(0, &Settings::default()), 1.0);
        assert_eq!(pace(COVER_FREE, &Settings::default()), 1.0);
        let mut last = 1.0;
        for n in 0..=COVER_FULL {
            let p = pace(n, &Settings::default());
            assert!(p <= last && p >= Settings::default().share(Setting::ThicketPace) - 1e-6, "pace {p} at {n}");
            last = p;
        }
        assert!((pace(COVER_FULL - 1, &Settings::default()) - Settings::default().share(Setting::ThicketPace)).abs() < 1e-6);
    }

    /// A tile of `n` trees at (q, r), on the flat ground.
    fn wooded(map: &Map, q: i32, r: i32, n: usize) {
        use common::{Cover, Content};
        let mut cover = Cover::NONE;
        for k in 0..n {
            cover = cover.with(k, Content::Pine);
        }
        map.insert(Qrz { q, r, z: 0 }, EntityType::Decorator(Decorator { cover, is_solid: false }));
    }

    /// A walk through a wood of one tree a tile covers what its pace gives,
    /// the same however the time is sliced; two trees make a wall.
    #[test]
    fn a_wood_short_of_full_is_walked_and_two_trees_stop_it() {
        let heading = Heading::from_slot(0);
        let input = walking(heading, true);
        let open = {
            let map = create_test_map();
            flat_ground(&map, 6);
            calculate_movement(input, 1000, &map).position.offset.xz().length()
        };
        let map = create_test_map();
        flat_ground(&map, 6);
        for q in -6..=6 {
            for r in -6..=6 {
                wooded(&map, q, r, 1);
            }
        }
        let whole = calculate_movement(input, 1000, &map);
        let mut sliced = input;
        for _ in 0..40 {
            sliced = carried(sliced, &calculate_movement(sliced, 25, &map));
        }
        assert!(whole.position.offset.abs_diff_eq(sliced.position.offset, 1e-3), "whole {:?} vs sliced {:?}", whole.position.offset, sliced.position.offset);
        let went = whole.position.offset.xz().length();
        let fullness = map.cover_at(0, 0).fullness();
        assert!(fullness < COVER_FULL);
        // The pace sets how far the walk goes; going round a trunk on
        // the way can only shorten it.
        let paced = open * pace(fullness, &Settings::default());
        assert!(went <= paced + 1e-3 && went > 0.8 * paced, "{went} against the pace's share {paced} of {open}");

        let map = create_test_map();
        flat_ground(&map, 6);
        let out = calculate_movement(input, 2000, &map);
        let far: Qrz = Qrz { q: 0, r: 0, z: 1 } + map.convert(out.position.offset);
        let first: Qrz = Qrz { q: 0, r: 0, z: 1 } + map.convert(out.position.offset / 20.0 * 3.0);
        assert!((first.q, first.r) != (0, 0) && (first.q, first.r) != (far.q, far.r), "the walk should cross more than one tile");
        wooded(&map, first.q, first.r, 2);
        let out = calculate_movement(input, 2000, &map);
        let here: Qrz = Qrz { q: 0, r: 0, z: 1 } + map.convert(out.position.offset);
        assert_eq!((here.q, here.r), (0, 0), "walked into a full tile");
        assert!(out.position.offset.xz().length() > 0.5, "stopped short of the face");
    }

    /// The same duration, split into 16 ms and 250 ms slices, reaches the
    /// same place: what lets the client and the server reproduce each other.
    #[test]
    fn result_is_independent_of_partition() {
        let map = create_test_map();
        flat_ground(&map, 6);
        let input = walking(Heading::from_slot(7), true);

        let whole = calculate_movement(input, 1000, &map);

        let mut sliced = input;
        let mut left = 1000;
        while left > 0 {
            let dt = left.min(16);
            let out = calculate_movement(sliced, dt, &map);
            sliced.position = out.position;
            sliced.airtime = out.airtime;
            left -= dt;
        }

        assert!(whole.position.offset.abs_diff_eq(sliced.position.offset, 1e-3),
            "whole {:?} vs sliced {:?}", whole.position.offset, sliced.position.offset);
        assert_eq!(whole.airtime, sliced.airtime);
    }

    /// A jump reaches the same apex and lands on the same millisecond
    /// however the time is sliced.
    #[test]
    fn jump_is_independent_of_partition() {
        let map = create_test_map();
        flat_ground(&map, 3);
        let input = MovementInput { airtime: Air::Rising(JUMP_DURATION_MS), ..walking(Heading::NORTH, false) };

        // Each way the time is sliced, the first of its slices that ends on
        // the ground, and one that ends a millisecond before it does not.
        let lands = JUMP_DURATION_MS + fall_time(rise(JUMP_DURATION_MS as f32), 0.0).ceil() as i16;
        for slice in [1, 7, 10, 50, 125, lands] {
            let before = run(run(input, lands - 1, slice, &map), (lands - 1) % slice, 1, &map);
            let whole = calculate_movement(input, lands - 1, &map);
            assert!((whole.position.offset.y - before.position.offset.y).abs() < 1e-3, "{slice} ms slices");
            assert_eq!((whole.airtime, before.airtime), (Air::Falling(lands - 1 - JUMP_DURATION_MS), whole.airtime), "{slice} ms slices");
            let landed = calculate_movement(MovementInput { airtime: before.airtime, ..before }, 1, &map);
            assert_eq!((landed.airtime, landed.position.offset.y), (Air::Grounded, 0.0), "{slice} ms slices");
        }
    }

    /// A walk down a hillside two levels a tile drops faster than any
    /// constant fall; gravity gathers speed, so a jump off the top still
    /// lands on the way down rather than floating to the foot.
    #[test]
    fn a_fall_catches_a_slope() {
        let map = create_test_map();
        let ground = EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false });
        for q in -2..=40 {
            for r in -3..=3 {
                map.insert(Qrz { q, r, z: -2 * q.max(0) }, ground);
            }
        }
        let mut input = MovementInput { airtime: Air::Rising(JUMP_DURATION_MS), ..walking(Heading::from_degrees(90.0), true) };
        let mut landed_at = None;
        for step in 1..=40 {
            let out = calculate_movement(input, 50, &map);
            input.position = out.position;
            input.airtime = out.airtime;
            if out.airtime.grounded() {
                landed_at = Some(step * 50);
                break;
            }
        }
        let landed_at = landed_at.expect("still airborne after two seconds down the slope");
        assert!(landed_at < 1500, "landed after {landed_at} ms");
        let where_ = input.position.reached(&map);
        assert!(where_.q >= 2, "landed on tile {where_:?}, not down the slope");
    }

    /// A walk off a ledge four levels high falls: the feet leave the
    /// ground at the edge and reach the foot only after the fall's time,
    /// never at the step that crosses the face.
    #[test]
    fn a_walk_off_a_ledge_falls() {
        let (map, input) = ledge();
        let mut input = input;
        let (mut airborne, mut y) = (0, input.position.offset.y);
        for tick in 0..80 {
            let out = calculate_movement(input, 16, &map);
            if out.airtime.airborne() {
                airborne += 1;
            }
            assert!(y - out.position.offset.y < RISE, "dropped more than a level in one tick at tick {tick}");
            y = out.position.offset.y;
            input.position = out.position;
            input.airtime = out.airtime;
        }
        assert!(airborne > 10, "stepped down four levels in {airborne} ticks of air");
        assert_eq!(input.airtime, Air::Grounded, "still falling: {:?}", input.position);
        assert!((input.position.offset.y + 4.0 * RISE).abs() < 1e-3, "never reached the foot: {:?}", input.position);
    }

    /// The walk leaves the ledge, and the fall drops, at the same moments
    /// however the time is sliced.
    #[test]
    fn a_fall_off_a_ledge_is_independent_of_partition() {
        let (map, start) = ledge();
        let at = |slice: i16| {
            let mut input = start;
            for _ in 0..400 / slice {
                let out = calculate_movement(input, slice, &map);
                input.position = out.position;
                input.airtime = out.airtime;
            }
            (input.position.offset, input.airtime)
        };
        let whole = at(400);
        assert!(matches!(whole.1, Air::Falling(age) if age > 0), "mid-fall at 400 ms: {whole:?}");
        for slice in [8, 16, 25, 50, 100] {
            let sliced = at(slice);
            assert!((whole.0 - sliced.0).length() < 1e-3, "{slice} ms slices: {sliced:?}, whole: {whole:?}");
            assert_eq!(whole.1, sliced.1, "{slice} ms slices");
        }
    }

    /// Ground four levels high to the west of q = 1 and low past it, and a
    /// walk east from the high ground's centre.
    fn ledge() -> (Map, MovementInput) {
        let map = create_test_map();
        let ground = EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false });
        for q in -3..=6 {
            for r in -3..=3 {
                map.insert(Qrz { q, r, z: if q <= 0 { 4 } else { 0 } }, ground);
            }
        }
        let east = Heading::from_hex(Qrz { q: 1, r: 0, z: 0 });
        let input = MovementInput { position: Position::at_tile(Qrz { q: 0, r: 0, z: 5 }), ..walking(east, true) };
        (map, input)
    }

    /// A fall gathers speed and then holds it: each equal slice drops more
    /// than the last until the speed is reached, then the same; however it
    /// is sliced it drops the same; and `fall_time` answers `fall`.
    #[test]
    fn a_fall_gathers_speed_to_its_terminal() {
        let slices: Vec<f32> = (0..60).map(|k| fall(k as f32 * 50.0, 50.0)).collect();
        let reached = slices.iter().position(|&d| (d - TERMINAL_SPEED * 50.0).abs() < 1e-5).expect("never reached its terminal speed");
        assert!(reached > 0 && slices[..reached].windows(2).all(|w| w[1] > w[0]), "gathered: {slices:?}");
        assert!(slices[reached..].iter().all(|&d| (d - TERMINAL_SPEED * 50.0).abs() < 1e-5), "held: {slices:?}");
        for (age, t) in [(0.0, 3000.0), (500.0, 2000.0), (1000.0, 100.0), (5000.0, 700.0)] {
            let split = fall(age, t / 3.0) + fall(age + t / 3.0, 2.0 * t / 3.0);
            assert!((fall(age, t) - split).abs() < 1e-3, "age {age}, {t} ms: {} whole, {split} split", fall(age, t));
            assert!((fall_time(fall(age, t), age) - t).abs() < 1e-2, "age {age}, {t} ms: fall_time {}", fall_time(fall(age, t), age));
        }
    }

    /// Standing still on a slope a level a tile, near the corner where two
    /// uphill neighbours meet and the surface stands two thirds of a level
    /// above the tile's own, the entity stays on the ground: no fall
    /// starts, and its height holds. Stepped as the client replays its
    /// inputs, at a fraction of the server's tick: a fall short enough to
    /// land inside one server tick shows on the client as several airborne.
    #[test]
    fn standing_on_a_slope_stays_grounded() {
        const CLIENT_TICK_MS: i16 = 16;
        let map = create_test_map();
        let ground = EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false });
        for q in -4..=4 {
            for r in -4..=4 {
                map.insert(Qrz { q, r, z: q }, ground);
            }
        }
        // The corner is the centroid of the three cells meeting there.
        let centre: Vec3 = map.convert(Qrz { q: 0, r: 0, z: 0 });
        let corner = (centre + map.convert(Qrz { q: 1, r: 0, z: 0 }) + map.convert(Qrz { q: 1, r: -1, z: 0 })) / 3.0;
        let toward = (corner - centre) * 0.85;
        let start = Position::new(Qrz { q: 0, r: 0, z: 1 }, Vec3::new(toward.x, 0.0, toward.z));
        let mut input = MovementInput { position: start, ..walking(Heading::NORTH, false) };
        let settled = calculate_movement(input, CLIENT_TICK_MS, &map);
        input.position = settled.position;
        input.airtime = settled.airtime;
        assert_eq!(settled.airtime, Air::Grounded, "on the ground once the feet find the surface");
        for tick in 0..60 {
            let out = calculate_movement(input, CLIENT_TICK_MS, &map);
            assert_eq!(out.airtime, Air::Grounded, "fell at tick {tick}");
            assert!((out.position.offset.y - settled.position.offset.y).abs() < 1e-5, "moved at tick {tick}: {} from {}", out.position.offset.y, settled.position.offset.y);
            input.position = out.position;
            input.airtime = out.airtime;
        }
    }

    /// The physics reads nothing of where its tile is: the same ground
    /// laid around a tile at the origin and around one millions of units
    /// out, walked with the same inputs — across faces, along a refused
    /// face, off a ledge and down to a landing — gives the same offsets,
    /// bit for bit. A world vector that far out keeps only quarter-unit
    /// steps, less than a tick's walk; the tile stands five levels up, so
    /// the heights are tested the same way.
    #[test]
    fn the_walk_is_the_same_however_far_out_the_tile_is() {
        let ground = EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false });
        let lay = |map: &Map, at: Qrz| {
            for q in -4..=4 {
                for r in -4..=4 {
                    // A slope to the east, a wall of two levels along r = 2.
                    let z = if r == 2 { 3 } else { q.max(0) };
                    map.insert(Qrz { q: at.q + q, r: at.r + r, z: at.z + z }, ground);
                }
            }
        };
        let run = |at: Qrz, bent: bool| {
            let map = create_test_map();
            lay(&map, at);
            if bent {
                bend(&map, at, 4, 2);
            }
            let mut input = MovementInput {
                position: Position::new(Qrz { z: at.z + 1, ..at }, Vec3::new(0.3, 0.0, -0.2)),
                turn: 1,
                since_step_ms: 0,
                ..walking(Heading::from_degrees(150.0), true)
            };
            let mut trace = Vec::new();
            for tick in 0..140 {
                if tick == 60 { input.airtime = Air::Rising(JUMP_DURATION_MS); }
                let out = calculate_movement(input, 16, &map);
                input.position = out.position;
                input.heading = out.heading;
                input.since_step_ms = out.since_step_ms;
                input.airtime = out.airtime;
                trace.push((out.position.offset, out.airtime, out.heading));
            }
            trace
        };
        for bent in [false, true] {
            let near = run(Qrz { q: 0, r: 0, z: 0 }, bent);
            let far = run(Qrz { q: -1_600_000, r: 2_400_000, z: 5 }, bent);
            assert!(near.iter().any(|(o, _, _)| o.xz().length() > 2.0), "the walk crossed faces: {:?}", near.last());
            assert!(near.iter().any(|(_, air, _)| air.airborne()) && near.last().unwrap().1.grounded(), "it jumped and landed");
            for (tick, (n, f)) in near.iter().zip(&far).enumerate() {
                assert_eq!(n, f, "tick {tick}, bent {bent}: near {n:?}, far {f:?}");
            }
        }
    }

    /// A jump's top clears a ledge two levels up and falls short of one
    /// three levels up: one level past what a step climbs.
    #[test]
    fn a_jump_climbs_one_level_past_a_step() {
        let top = rise(JUMP_DURATION_MS as f32);
        assert!(top > 2.0 * RISE, "a jump of {top} misses a two-level ledge");
        assert!(top < 3.0 * RISE, "a jump of {top} clears a three-level ledge");
    }

    /// On foot a level up is walked and two are refused; feet a jump over
    /// the ground they left top two and no more.
    #[test]
    fn a_level_is_walked_and_two_are_jumped() {
        let map = create_test_map();
        let ground = EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false });
        for (q, z) in [(0, 0), (1, 1), (-1, 2), (2, 3)] {
            map.insert(Qrz { q, r: 0, z }, ground);
        }
        let (tile, floor) = (Qrz { q: 0, r: 0, z: 1 }, Some(Qrz { q: 0, r: 0, z: 0 }));
        let refused = |q: i32, y: f32| is_tile_blocked(tile, floor, Qrz { q, r: 0, z: 1 }, y, f32::INFINITY, &map);
        assert!(!refused(1, 0.0), "a level up is refused on foot");
        assert!(refused(-1, 0.0), "two levels up are walked");
        assert!(!refused(-1, common::grid::JUMP as f32 * RISE), "a jump's height does not top two levels");
        // From a tile it shares no edge with the check is the levels' alone.
        assert!(refused(2, common::grid::JUMP as f32 * RISE), "a jump's height tops three levels");
    }

    /// Over broken ground, walkers sent every way, jumping as they go,
    /// never come to stand further over the ground they last stood on
    /// than a jump carries them from it. That ground is the surface,
    /// which climbs toward a tile a level up, so a jump from the top of a
    /// slope tops a level more than one from its tile's own.
    #[test]
    fn a_rise_is_topped_only_within_a_jump_of_the_ground_left() {
        let map = create_test_map();
        let ground = EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false });
        const R: i32 = 14;
        // Broken ground: every kind of edge, walls among them, in reach of
        // every tile.
        let level = |q: i32, r: i32| {
            let h = (q.wrapping_mul(73_856_093) ^ r.wrapping_mul(19_349_663)).rem_euclid(97);
            match h % 8 {
                0 => 9 + h % 5,
                1 | 2 => 3 + h % 4,
                _ => h % 3,
            }
        };
        for q in -R..=R {
            for r in -R..=R {
                map.insert(Qrz { q, r, z: level(q, r) }, ground);
            }
        }
        let (mut crossed, mut jumped) = (0, 0);
        for start in [(0, 0), (3, -2), (-4, 1), (2, 5), (-1, -6)] {
            for slot in 0..24 {
                let at = Qrz { q: start.0, r: start.1, z: level(start.0, start.1) + 1 };
                let mut input = MovementInput { position: Position::at_tile(at), turn: 1, ..walking(Heading::from_slot(slot), true) };
                let mut stood = (at, level(at.q, at.r));
                for tick in 0..1500 {
                    if tick % 40 == 0 && input.airtime.grounded() {
                        input.airtime = Air::Rising(JUMP_DURATION_MS);
                    }
                    let out = calculate_movement(input, 8, &map);
                    let now: Qrz = out.position.tile + map.convert(out.position.offset);
                    if now.flat_distance(&Qrz { q: 0, r: 0, z: 0 }) >= R {
                        break;
                    }
                    if out.airtime.grounded() && (now.q, now.r) != (stood.0.q, stood.0.r) {
                        let up = level(now.q, now.r) - stood.1;
                        assert!(up <= common::grid::JUMP as i32 + 1, "went up {up} levels from {:?} to {now:?}", stood.0);
                        crossed += 1;
                        jumped += (up >= common::grid::JUMP as i32) as i32;
                        stood = (now, level(now.q, now.r));
                    }
                    let mut position = out.position;
                    position.rebase(position.reached(&map), &map);
                    input = MovementInput { position, heading: out.heading, since_step_ms: out.since_step_ms, airtime: out.airtime, ..input };
                }
            }
        }
        assert!(crossed > 500 && jumped > 5, "the walkers went nowhere: {crossed} tiles, {jumped} jumps");
    }

    #[test]
    fn feet_stay_on_the_surface() {
        let map = create_test_map();
        flat_ground(&map, 3);
        let out = calculate_movement(walking(Heading::from_slot(9), true), 300, &map);
        let centre: Vec3 = map.convert(Qrz { q: 0, r: 0, z: 1 });
        let world = centre + out.position.offset;
        let here: Qrz = map.convert(world);
        let (floor, _) = map.get_by_qr(here.q, here.r).unwrap();
        assert!((world.y - surface_y(world.xz(), floor, &map)).abs() < 1e-5);
    }

    /// How deep the bodies in the water tests float: a little under a level.
    const DRAFT: f32 = 1.0;

    /// Flat ground at z = 0 out to `radius`, water standing at the z-level
    /// `w` over every tile with `q` at or below `shore`, and a walker of
    /// [`DRAFT`] standing on the ground at the centre.
    fn lake(w: i32, shore: i32) -> (Map, MovementInput) {
        let map = create_test_map();
        flat_ground(&map, 6);
        for q in -6..=shore {
            for r in -6..=6 {
                map.set_water(Qrz { q, r, z: 0 }, Some(w));
            }
        }
        (map, MovementInput { draft: DRAFT, ..walking(Heading::NORTH, false) })
    }

    /// A fall is as old as it was where it came down, however its time is
    /// sliced: younger for one going on down a slope, as the ground fell from
    /// it, no older for one going up one, and none into deep water or onto a
    /// bouncer, which take it.
    #[test]
    fn a_fall_is_told_by_what_it_comes_down_on() {
        const LEVELS: f32 = 20.0;
        let whole = fall_time(LEVELS * RISE, 0.0).ceil() as u16;
        let fell = |map: &Map, mut input: MovementInput, slice: i16| {
            input.position.offset.y += LEVELS * RISE;
            input.airtime = Air::Falling(0);
            let mut fell = 0;
            for _ in 0..3000 / slice {
                let out = calculate_movement(input, slice, map);
                fell = fell.max(out.fell_ms);
                input = MovementInput { airtime: out.airtime, ..carried(input, &out) };
            }
            fell
        };
        let flat = create_test_map();
        flat_ground(&flat, 30);
        for slice in [1, 16, 250, 3000] {
            assert_eq!(fell(&flat, walking(Heading::NORTH, false), slice), whole, "{slice} ms slices");
            assert_eq!(fell(&flat, walking(Heading::NORTH, true), slice), whole, "going ahead, {slice} ms slices");
        }
        let hill = create_test_map();
        for (q, r) in (-60..=60).flat_map(|q| (-60..=60).map(move |r| (q, r))) {
            hill.insert(Qrz { q, r, z: -q }, EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: true }));
        }
        let going = |degrees: f32| MovementInput { movement_speed: 2.0 * MOVEMENT_SPEED, ..walking(Heading::from_degrees(degrees), true) };
        let (down, up) = (going(90.0), going(270.0));
        let of = |input: MovementInput| {
            let out = calculate_movement(MovementInput { airtime: Air::Falling(0), position: Position { offset: Vec3::Y * LEVELS * RISE, ..input.position }, ..input }, 3000, &hill);
            out.fell_ms
        };
        // It is longer falling after the ground, and comes down on it no harder
        // than what it gains on it
        assert!(of(down) < whole + 200 && of(down) > whole / 2, "{} against {whole}", of(down));
        assert!(of(up) < whole, "up a slope it has less far to fall: {}", of(up));
        assert_eq!(fell(&lake(3, 6).0, lake(3, 6).1, 16), 0, "deep water takes it");
        assert!(fell(&lake(1, 6).0, lake(1, 6).1, 16) > 0, "shallow does not");
        assert_eq!(fell(&sprung(5, 0), walking(Heading::NORTH, false), 16), 0, "and a bouncer throws it again");
    }

    /// Runs `input` `ms` milliseconds in `slice` millisecond steps.
    fn run(mut input: MovementInput, ms: i16, slice: i16, map: &Map) -> MovementInput {
        for _ in 0..ms / slice {
            let out = calculate_movement(input, slice, map);
            input = MovementInput { airtime: out.airtime, ..carried(input, &out) };
        }
        input
    }

    /// Water deeper than its draft holds a body with its waterline on the
    /// surface, and the water is its floor; water shallower is waded, the
    /// feet on the bed.
    #[test]
    fn deep_water_floats_a_body_and_shallow_water_is_waded() {
        let (map, input) = lake(3, 6);
        let out = calculate_movement(input, 16, &map);
        let water = water_y_from(input.position.tile, map.get_by_qr(0, 0).unwrap().0, &map).unwrap();
        assert!((out.position.offset.y - (water - DRAFT)).abs() < 1e-5, "held at {}, the water at {water}", out.position.offset.y);
        assert_eq!(out.airtime, Air::Grounded, "the water holds it up");
        assert!(swimming(out.position, DRAFT, &map));

        let (map, input) = lake(1, 6);
        let out = calculate_movement(input, 16, &map);
        assert!(out.position.offset.y.abs() < 1e-5, "wading stands on the bed: {}", out.position.offset.y);
        assert!(!swimming(out.position, DRAFT, &map));
    }

    /// A river's surface slopes from one tile's water to the next where
    /// they stand in reach, and a body rides it: on the edge the two tiles
    /// share it is held at one height from either, between their middles'.
    #[test]
    fn a_body_rides_a_rivers_slope() {
        let map = create_test_map();
        flat_ground(&map, 6);
        map.set_water(Qrz { q: 0, r: 0, z: 0 }, Some(common::grid::Ground::through(4.3)));
        map.set_water(Qrz { q: 1, r: 0, z: 0 }, Some(common::grid::Ground::through(3.6)));
        let tile = Qrz { q: 0, r: 0, z: 0 };
        let across: Vec3 = map.convert(Qrz { q: 1, r: 0, z: 0 });
        let edge = across.xz() / 2.0;
        let (high, low) = (water_y_from(tile, map.get_by_qr(0, 0).unwrap().0, &map).unwrap(), water_y_from(tile, map.get_by_qr(1, 0).unwrap().0, &map).unwrap());
        let from_high = water_y_under(tile, edge, tile, &map).unwrap();
        let from_low = water_y_under(tile, edge, Qrz { q: 1, r: 0, z: 0 }, &map).unwrap();
        assert!((from_high - from_low).abs() < 1e-4, "the edge from either tile: {from_high} and {from_low}");
        assert!(from_high < high - 1e-3 && from_high > low + 1e-3, "{from_high} between {low} and {high}");
        assert!((water_y_under(tile, Vec2::ZERO, tile, &map).unwrap() - high).abs() < 1e-5, "its middle is the tile's own");
        assert!((support_y_from(tile, edge, tile, DRAFT, &map) - (from_high - DRAFT)).abs() < 1e-5, "a body floats on the slope");
    }

    /// A body that declares no draft walks the bed at any depth.
    #[test]
    fn a_body_that_never_floats_walks_the_bed() {
        let (map, input) = lake(6, 6);
        let input = MovementInput { draft: f32::INFINITY, ..input };
        let out = calculate_movement(input, 16, &map);
        assert!(out.position.offset.y.abs() < 1e-5, "{}", out.position.offset.y);
        assert!(!swimming(out.position, f32::INFINITY, &map));
    }

    /// Dry ground is walked fastest, wading slower, and swimming slowest of
    /// all, however deep the water past its draft.
    #[test]
    fn the_deeper_the_water_the_slower_until_it_swims() {
        let reach = |w: Option<i32>| {
            let (map, input) = lake(w.unwrap_or(0), if w.is_some() { 6 } else { -7 });
            calculate_movement(MovementInput { course: Some(Course::AHEAD), ..input }, 400, &map).position.offset.xz().length()
        };
        let (dry, wading, swum, deeper) = (reach(None), reach(Some(1)), reach(Some(3)), reach(Some(6)));
        assert!(dry > wading && wading > swum, "dry {dry}, wading {wading}, swimming {swum}");
        assert!((swum - deeper).abs() < 1e-5, "swimming deeper went {deeper}, not {swum}");
    }

    /// A swimmer jumps from the water and comes back down onto it.
    #[test]
    fn a_jump_from_the_water_lands_back_on_it() {
        let (map, input) = lake(3, 6);
        let floating = calculate_movement(input, 16, &map);
        let input = MovementInput { airtime: Air::Rising(JUMP_DURATION_MS), ..carried(input, &floating) };
        let up = calculate_movement(input, JUMP_DURATION_MS, &map);
        assert!(up.position.offset.y > floating.position.offset.y + 1.0, "rose to {}", up.position.offset.y);
        let down = run(MovementInput { airtime: up.airtime, ..carried(input, &up) }, 2000, 16, &map);
        assert_eq!(down.airtime, Air::Grounded, "still in the air");
        assert!((down.position.offset.y - floating.position.offset.y).abs() < 1e-5, "came down to {}", down.position.offset.y);
    }

    /// A walk off a ledge into deep water falls onto its surface, not the
    /// bed under it.
    #[test]
    fn a_fall_into_deep_water_lands_on_it() {
        let (map, input) = ledge();
        for q in 1..=6 {
            for r in -3..=3 {
                map.set_water(map.get_by_qr(q, r).unwrap().0, Some(2));
            }
        }
        let input = MovementInput { draft: DRAFT, ..input };
        let out = run(input, 2000, 16, &map);
        let here: Qrz = out.position.tile + map.convert(out.position.offset);
        let water = water_y_from(out.position.tile, map.get_by_qr(here.q, here.r).unwrap().0, &map).expect("in the water");
        assert_eq!(out.airtime, Air::Grounded);
        assert!((out.position.offset.y - (water - DRAFT)).abs() < 1e-5, "landed at {}, the water at {water}", out.position.offset.y);
    }

    /// A swimmer swims on under a roof the lake runs under, held at one
    /// height, and the water over a pool on that roof is none of its.
    #[test]
    fn a_swimmer_swims_on_under_a_roof() {
        let (map, input) = lake(3, 6);
        let ground = EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false });
        for q in 1..=6 {
            for r in -6..=6 {
                let over = Qrz { q, r, z: 20 };
                map.insert(over, ground);
                map.set_water(over, Some(22));
                map.insert_under(q, r, common::grid::Floor { ground: common::grid::Ground::level(0), roof: 17.into(), water: Some(3.into()) }, ground);
            }
        }
        let east = Heading::from_hex(Qrz { q: 1, r: 0, z: 0 });
        let floating = calculate_movement(input, 16, &map);
        let out = run(MovementInput { heading: east, course: Some(Course::AHEAD), airtime: Air::Grounded, ..carried(input, &floating) }, 1200, 16, &map);
        let here: Qrz = out.position.tile + map.convert(out.position.offset);
        assert!(here.q >= 2, "never swam under it: {here:?}");
        assert!(swimming(out.position, DRAFT, &map));
        assert!((out.position.offset.y - floating.position.offset.y).abs() < 1e-5, "left the surface: {} from {}", out.position.offset.y, floating.position.offset.y);
    }

    /// A swimmer walks out onto a bank one level above the water's, and
    /// jumps one two above.
    #[test]
    fn a_swimmer_walks_one_level_out_and_jumps_two() {
        let ground = EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false });
        let east = Heading::from_hex(Qrz { q: 1, r: 0, z: 0 });
        let out_onto = |bank: i32, jump: bool| {
            let (map, input) = lake(3, 0);
            for q in 1..=6 {
                for r in -6..=6 {
                    map.insert(Qrz { q, r, z: bank }, ground);
                }
            }
            // Floating near the bank, so a jump meets it high.
            let near = east.to_world_dir() * 0.55;
            let input = MovementInput { position: Position::new(input.position.tile, Vec3::new(near.x, 0.0, near.y)), ..input };
            let input = MovementInput { airtime: Air::Grounded, ..carried(input, &calculate_movement(input, 16, &map)) };
            let input = MovementInput { heading: east, course: Some(Course::AHEAD), airtime: if jump { Air::Rising(JUMP_DURATION_MS) } else { Air::Grounded }, ..input };
            let out = run(input, 400, 16, &map);
            let here: Qrz = out.position.tile + map.convert(out.position.offset);
            here.q
        };
        // The water at 3 covers the level 2 and stands under 3.
        assert!(out_onto(3, false) > 0, "never walked out onto a bank one level up");
        assert_eq!(out_onto(4, false), 0, "walked up a bank two levels up");
        assert!(out_onto(4, true) > 0, "never jumped a bank two levels up");
    }

    /// Wading into deep water and swimming on reaches the same place however
    /// the time is sliced.
    #[test]
    fn swimming_is_independent_of_partition() {
        let (map, input) = lake(2, -1);
        for q in 0..=6 {
            for r in -6..=6 {
                map.set_water(Qrz { q, r, z: 0 }, Some(1));
            }
        }
        let west = Heading::from_hex(Qrz { q: -1, r: 0, z: 0 });
        let input = MovementInput { heading: west, course: Some(Course::AHEAD), position: Position::at_tile(Qrz { q: 2, r: 0, z: 1 }), ..input };
        let whole = run(input, 1000, 1000, &map);
        assert!(swimming(whole.position, DRAFT, &map), "never swam: {:?}", whole.position);
        for slice in [8, 10, 20, 25, 40, 50, 125] {
            let sliced = run(input, 1000, slice, &map);
            assert!((whole.position.offset - sliced.position.offset).length() < 1e-3, "{slice} ms slices: {:?}, whole: {:?}", sliced.position, whole.position);
        }
    }

    /// A wall over the flat ground at `(q, r)`: too tall to jump.
    fn cliff(map: &Map, q: i32, r: i32) {
        let ground = EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false });
        map.insert(Qrz { q, r, z: common::grid::JUMP as i32 + 1 }, ground);
    }

    /// A wall met at an angle is slid along: the heading's component along
    /// the face is kept and the rest is lost, so the run along the wall grows
    /// with the angle of incidence from nothing head-on, and the wall is
    /// never entered.
    #[test]
    fn a_wall_is_slid_along_by_the_angle_of_incidence() {
        let map = create_test_map();
        flat_ground(&map, 3);
        cliff(&map, 1, 0);
        let here = Qrz { q: 0, r: 0, z: 1 };
        let wall = Qrz { q: 1, r: 0, z: 1 };
        let face = map.outline(Qrz { q: 0, r: 0, z: 0 }, here).sides().into_iter().find(|side| side.facing == (wall.q - here.q, wall.r - here.r)).unwrap();
        let (normal, mid) = (face.out, face.from + face.along * (face.length / 2.0));
        let along = normal.perp();
        let centre: Vec3 = map.convert(here);
        let start = mid - normal * 0.1 - centre.xz();

        let run = |slot: u8| {
            let position = Position::new(here, Vec3::new(start.x, 0.0, start.y));
            let input = MovementInput { position, ..walking(Heading::from_slot(slot), true) };
            let out = calculate_movement(input, 50, &map);
            let ended: Qrz = map.convert(centre + out.position.offset);
            assert_ne!((ended.q, ended.r), (wall.q, wall.r), "slot {slot} entered the wall");
            let moved = out.position.offset.xz() - start;
            assert!(moved.dot(normal) <= 0.1 + 1e-5, "slot {slot} passed the face");
            moved.dot(along)
        };

        // The face's normal is the slot-8 bearing; slots 3 to 13 press toward it.
        let runs: Vec<f32> = (3..=13).map(run).collect();
        assert!(runs[5].abs() < 1e-4, "head-on stands: {}", runs[5]);
        for pair in runs.windows(2) {
            assert!(pair[0] < pair[1], "the run along the face grows with the incidence: {runs:?}");
        }
    }

    /// A walk into a wall at an angle, along it and round its end reaches
    /// the same place in 16 ms and 125 ms slices, and walks on past it.
    #[test]
    fn a_slide_is_independent_of_partition() {
        let map = create_test_map();
        flat_ground(&map, 6);
        cliff(&map, 1, 0);
        let input = walking(Heading::from_slot(9), true);

        let whole = calculate_movement(input, 1000, &map);
        let mut sliced = input;
        let mut left = 1000;
        while left > 0 {
            let dt = left.min(16);
            let out = calculate_movement(sliced, dt, &map);
            sliced.position = out.position;
            sliced.airtime = out.airtime;
            left -= dt;
        }
        assert!(whole.position.offset.abs_diff_eq(sliced.position.offset, 1e-3),
            "whole {:?} vs sliced {:?}", whole.position.offset, sliced.position.offset);

        let centre: Vec3 = map.convert(input.position.tile);
        let ended: Qrz = map.convert(centre + whole.position.offset);
        assert!(ended.q >= 1 && (ended.q, ended.r) != (1, 0), "walked on past the wall: {ended:?}");
    }

    /// Two walls meeting at a corner hold an entity pushed into it: each
    /// face's slide runs into the other, and the walk ends without progress.
    #[test]
    fn a_concave_corner_holds() {
        let map = create_test_map();
        flat_ground(&map, 3);
        cliff(&map, 1, 0);
        cliff(&map, 0, 1);
        let into_corner = Heading::from_slot(10);
        let centre: Vec3 = map.convert(Qrz { q: 0, r: 0, z: 1 });

        let first = calculate_movement(walking(into_corner, true), 250, &map);
        let input = MovementInput { position: first.position, ..walking(into_corner, true) };
        let more = calculate_movement(input, 250, &map);

        let ended: Qrz = map.convert(centre + more.position.offset);
        assert_eq!((ended.q, ended.r), (0, 0), "held in the corner: {:?}", more.position.offset);
        assert!(more.position.offset.xz().abs_diff_eq(first.position.offset.xz(), 1e-4), "no progress once held");
    }

    /// High over flat ground, facing north.
    fn aloft(air: Air) -> MovementInput {
        let mut input = walking(Heading::NORTH, false);
        input.position.offset.y = 40.0 * RISE;
        MovementInput { airtime: air, ..input }
    }

    /// A press jumps from the ground, does nothing to a jump that has yet to
    /// leave it, opens a glider in the air and lets it go again. A rider's
    /// jump is its horse's, and the glider it opens gets it off the horse,
    /// and nothing else.
    #[test]
    fn a_press_jumps_then_opens_a_glider_then_lets_it_go() {
        let settings = Settings::default();
        for afoot in [Status::default(), Status { burden: true, ..default() }] {
            let riding = Status { mounted: Some(mount::Kind::Horse), ..afoot };
            for before in [afoot, riding] {
                let mut status = before;
                let jumped = press(Air::Grounded, None, None, &mut status, &mut Carry::default(), &settings);
                assert!(matches!(jumped, Air::Crouching { .. }));
                assert_eq!(press(jumped, None, None, &mut status, &mut Carry::default(), &settings), jumped, "a press in the crouch");
                assert_eq!(status, before, "a rider jumps on its horse");
                for air in [Air::Rising(100), Air::Falling(300)] {
                    let mut status = before;
                    assert_eq!(press(air, None, None, &mut status, &mut Carry::default(), &settings), Air::Gliding, "from {air:?}");
                    assert_eq!(status, afoot, "it glides afoot");
                    assert!(matches!(press(Air::Gliding, None, None, &mut status, &mut Carry::default(), &settings), Air::Falling(_)));
                    assert_eq!(status, afoot, "and falls so");
                }
            }
        }
    }

    /// A glide sinks slower than a fall, carries its bearer ahead with no
    /// key held, and comes out the same however the time is sliced, at
    /// whatever an admin may set it to.
    #[test]
    fn a_glide_sinks_slowly_and_carries_ahead_whatever_the_partition() {
        let map = create_test_map();
        flat_ground(&map, 26);
        for end in [|setting: Setting| setting.default(), |setting: Setting| setting.range().0, |setting: Setting| setting.range().1] {
            let mut settings = Settings::default();
            for setting in [Setting::GlidePace, Setting::GlideSink, Setting::GlideTurn] {
                settings.set(setting, end(setting));
            }
            let at = |air: Air, slice: i16| {
                let mut input = MovementInput { settings, ..aloft(air) };
                for _ in 0..1000 / slice {
                    let out = calculate_movement(input, slice, &map);
                    input = MovementInput { airtime: out.airtime, ..carried(input, &out) };
                }
                input
            };
            let (glided, fell) = (at(Air::Gliding, 1000), at(Air::Falling(0), 1000));
            assert_eq!(glided.airtime, Air::Gliding);
            assert!(glided.position.offset.y > fell.position.offset.y, "it sank no slower than it falls");
            assert!(glided.position.offset.y < aloft(Air::Gliding).position.offset.y, "it never sank");
            assert!(glided.position.offset.z < -1.0, "it was not carried north: {:?}", glided.position.offset);
            assert_eq!(fell.position.offset.xz(), Vec2::ZERO, "a fall with no key held goes nowhere");
            for slice in [8, 25, 40, 50, 125] {
                let sliced = at(Air::Gliding, slice);
                assert!((glided.position.offset - sliced.position.offset).length() < 1e-3, "{slice} ms slices: {:?} against {:?}", sliced.position, glided.position);
            }
        }
    }

    /// However slow and steep an admin sets the glide, it sinks no faster
    /// over the ground than the slope the world may count on, on the bearing
    /// furthest off a glide's own.
    #[test]
    fn a_glide_is_no_steeper_than_the_world_counts_on() {
        let map = create_test_map();
        flat_ground(&map, 26);
        let mut settings = Settings::default();
        settings.set(Setting::GlidePace, i32::MIN);
        settings.set(Setting::GlideSink, i32::MAX);
        let from = MovementInput { settings, ..aloft(Air::Gliding) };
        let (before, after) = (from.position.offset, calculate_movement(from, 1000, &map).position.offset);
        let sunk = (before.y - after.y) as f64 / RISE as f64;
        let ahead = before.xz().distance(after.xz()) as f64 / (common::grid::HEX_RADIUS as f64 * 3f64.sqrt());
        let along = ahead * (std::f64::consts::PI / 24.0).cos();
        assert!(sunk <= world::island::FLIGHT * along, "it sinks {sunk} levels over {along} tiles");
    }

    /// The ground ends a glide, and a glider let go falls on from the
    /// glide's own speed.
    #[test]
    fn landing_ends_a_glide_and_letting_go_falls_on_at_its_speed() {
        let map = create_test_map();
        flat_ground(&map, 40);
        let mut input = aloft(Air::Gliding);
        input.position.offset.y = 2.0 * RISE;
        let landed = run(input, 4000, 16, &map);
        assert_eq!(landed.airtime, Air::Grounded);
        let still = run(landed, 500, 16, &map);
        assert_eq!(still.position.offset.xz(), landed.position.offset.xz(), "it glided on along the ground");

        let let_go = MovementInput { airtime: press(Air::Gliding, None, None, &mut Status::default(), &mut Carry::default(), &Settings::default()), ..aloft(Air::Gliding) };
        let (before, after) = (calculate_movement(aloft(Air::Gliding), 16, &map), calculate_movement(let_go, 16, &map));
        let (glide, fall) = (aloft(Air::Gliding).position.offset.y - before.position.offset.y, let_go.position.offset.y - after.position.offset.y);
        assert!(fall >= glide && fall < glide * 1.5, "the first tick of the fall drops {fall} against the glide's {glide}");
    }
    /// A rider crouches as its horse does, and a crouch of no length is
    /// none: the jump leaves the ground at once.
    #[test]
    fn a_crouch_is_as_long_as_its_body_asks() {
        let mut settings = Settings::default();
        settings.set(Setting::JumpCrouch, 40);
        settings.set(Setting::JumpGather, 70);
        settings.set(Setting::JumpCrouchPace, 30);
        settings.set(Setting::JumpGatherPace, 60);
        for (mounted, left, pace) in [(None, 40, 30), (Some(mount::Kind::Skis), 40, 30), (Some(mount::Kind::Horse), 70, 60)] {
            let player = EntityType::Actor(crate::components::entity_type::actor::ActorImpl::new(
                crate::components::entity_type::actor::Origin::Evolved,
                crate::components::entity_type::actor::Approach::Direct,
                crate::components::entity_type::actor::Resilience::Vital,
                ActorIdentity::Player(Default::default()),
            ));
            let pressed = press(Air::Grounded, None, Some(&player), &mut Status { mounted, ..default() }, &mut Carry::default(), &settings);
            assert_eq!(pressed, Air::Crouching { left, pace, rises: JUMP_DURATION_MS }, "mounted {mounted:?}");
        }
        settings.set(Setting::JumpCrouch, 0);
        assert_eq!(press(Air::Grounded, None, None, &mut Status::default(), &mut Carry::default(), &settings), Air::Rising(JUMP_DURATION_MS));
    }

    /// Winding up to jump it runs on over the ground at the share of its
    /// pace it keeps, to a stand where that is none, and rises on the same
    /// millisecond, at its whole pace again, however the time is sliced.
    #[test]
    fn a_crouch_is_run_through_and_then_rises() {
        let map = create_test_map();
        flat_ground(&map, 6);
        let running = walking(Heading::NORTH, true);
        let crouching = |pace: u8| MovementInput { airtime: Air::Crouching { left: 100, pace, rises: JUMP_DURATION_MS }, ..running };
        let input = crouching(50);
        for (pace, slice) in [0, 50, 100].into_iter().flat_map(|pace| [1, 9, 11, 33, 99].map(|slice| (pace, slice))) {
            let ran = calculate_movement(MovementInput { pace: pace as f32 / 100.0, ..running }, 99, &map);
            let crouched = run(crouching(pace), 99, slice, &map);
            assert_eq!(crouched.airtime, Air::Crouching { left: 1, pace, rises: JUMP_DURATION_MS }, "{slice} ms slices");
            assert!(crouched.position.offset.distance(ran.position.offset) < 1e-3, "at {pace}, {slice} ms slices: {:?} against {:?}", crouched.position.offset, ran.position.offset);
        }
        let (up, off) = (run(input, 100, 1, &map), run(input, 110, 1, &map));
        let went = off.position.offset.xz().distance(up.position.offset.xz());
        assert!((went - MOVEMENT_SPEED * 10.0).abs() < 1e-3, "off the ground it went {went} in ten milliseconds");
        for slice in [1, 16, 40, 160] {
            let risen = run(input, 160, slice, &map);
            assert_eq!(risen.airtime, Air::Rising(JUMP_DURATION_MS - 60), "{slice} ms slices");
            let height = rise(JUMP_DURATION_MS as f32) - rise((JUMP_DURATION_MS - 60) as f32);
            assert!((risen.position.offset.y - height).abs() < 1e-3, "{slice} ms slices rose to {}", risen.position.offset.y);
        }
    }

    /// Run off a ledge before its crouch is out, a jump rises from the edge
    /// rather than falling, on the same moment however the time is sliced.
    #[test]
    fn a_crouch_run_off_a_ledge_still_jumps() {
        let (map, start) = ledge();
        let after = |slice: i16| run(MovementInput { airtime: Air::Crouching { left: 5000, pace: 100, rises: JUMP_DURATION_MS }, ..start }, 800, slice, &map);
        let fell = run(start, 800, 1, &map);
        let whole = after(800);
        assert!(whole.position.offset.y > fell.position.offset.y + RISE, "it left the edge at {:?} in {:?}", whole.position.offset, whole.airtime);
        for slice in [1, 16, 50, 100] {
            let sliced = after(slice);
            assert_eq!(sliced.airtime, whole.airtime, "{slice} ms slices");
            assert!(sliced.position.offset.distance(whole.position.offset) < 1e-3, "{slice} ms slices: {:?} against {:?}", sliced.position.offset, whole.position.offset);
        }
    }

    /// Ground with one tall circle standing in the way north, its centre
    /// and its top over the level a walker there is measured from.
    fn pillar() -> (Map, Vec2, f32) {
        let map = create_test_map();
        flat_ground(&map, 12);
        let centre = Vec2::new(0.0, -3.0);
        map.set_solids((0, 0), &[(centre, 0.8, 2.0)]);
        (map, centre, 2.0)
    }

    /// Nothing past the rings read reaches a walker, or it would stand
    /// inside what it had not met the moment it changed tiles.
    #[test]
    fn nothing_past_the_rings_read_reaches_a_walker() {
        let spacing = 3f32.sqrt() * common::grid::HEX_RADIUS;
        let share = common::SLOT_SHARE as f32 + common::SLOT_JITTER as f32;
        let out = Vec2::new(share, common::SLOT_JITTER as f32).length() * spacing;
        let trunks = common::cover::PINE_FORMS.iter().chain(&common::cover::DECIDUOUS_FORMS).map(|form| form.trunk * common::cover::tree_scale(form.height, 1.0));
        let widest = trunks.fold(common::cover::BOULDER_RADIUS * common::cover::BOULDER_LARGE, f32::max);
        let map = create_test_map();
        let nearest = Qrz::default().ring(FOOTPRINT_RINGS + 1).into_iter().map(|at| map.convert(at).xz().length()).fold(f32::INFINITY, f32::min);
        assert!(out + widest + WALKER_RADIUS + common::grid::HEX_RADIUS + common::corner::Bend::MOST < nearest);
    }

    /// What stands is gone round by feet under its top and passed over by
    /// feet above it.
    #[test]
    fn a_glide_passes_over_what_it_is_above_and_goes_round_what_it_is_not() {
        let site = common::SITE_SLOTS[0][0];
        let cover = common::Cover::NONE.with(0, common::Content::Pine);
        let (map, trunk) = wood(cover, site);
        let height = solid_extent(cover, 0, -1, site).unwrap().1;
        let past = |y: f32| {
            let mut input = MovementInput { airtime: Air::Gliding, ..walking_from(trunk + Vec2::new(0.1, 1.5)) };
            input.position.offset.y = y;
            run(input, 320, 16, &map).position.offset.xz()
        };
        let over = past(height + 2.0);
        assert!((over.x - trunk.x - 0.1).abs() < 1e-4 && over.y < trunk.y, "turned aside over the tree: {over:?} against {trunk:?}");
        let under = past(height * 0.5);
        assert!(under.distance(trunk) >= trunk_keep(cover) - 1e-3, "through the trunk: {under:?} against {trunk:?}");
    }

    /// A full tile keeps out feet under what stands in it, lets over feet
    /// above it, and one that is built on is closed at any height.
    #[test]
    fn a_full_tile_is_passed_over_from_above_unless_it_is_built_on() {
        let map = create_test_map();
        flat_ground(&map, 3);
        let (floor, next) = (Some(Qrz { q: 0, r: 0, z: 0 }), Qrz { q: 1, r: 0, z: 1 });
        let refused = |y: f32| is_tile_blocked(Qrz { q: 0, r: 0, z: 1 }, floor, next, y, f32::INFINITY, &map);
        wooded(&map, 1, 0, 2);
        assert!(refused(0.0) && refused(1.0) && !refused(100.0));
        let built = common::building::annexed_to(common::Cover::NONE, (1, 0), (2, 0)).and_then(common::building::annexed).unwrap();
        map.insert(Qrz { q: 1, r: 0, z: 0 }, EntityType::Decorator(Decorator { cover: built, is_solid: false }));
        assert!(refused(0.0) && refused(100.0), "over a building");
        // Come down in a wood, one walks out of it
        wooded(&map, 0, 0, 2);
        assert!(refused(0.0));
        wooded(&map, 1, 0, 2);
        assert!(!refused(0.0), "shut in the wood");
    }

    /// A glide that comes down on something lands on its top and stands
    /// there; walking off its edge is a fall to the ground, on the same
    /// moment however the time is sliced.
    #[test]
    fn coming_down_on_something_lands_on_its_top_and_walking_off_falls() {
        let (map, centre, top) = pillar();
        let mut input = MovementInput { airtime: Air::Falling(0), ..walking_from(centre) };
        input.course = None;
        input.position.offset.y = top + 2.0;
        let stood = run(input, 2000, 16, &map);
        assert_eq!(stood.airtime, Air::Grounded);
        assert!((stood.position.offset.y - top).abs() < 1e-3, "stood at {} on a top at {top}", stood.position.offset.y);
        assert_eq!(stood.position.offset.xz(), centre, "it was put aside");

        let off = MovementInput { course: Some(Course::AHEAD), ..stood };
        let whole = run(off, 400, 400, &map);
        assert!(matches!(whole.airtime, Air::Falling(_)), "never left the top: {:?}", whole.airtime);
        for slice in [8, 10, 16, 25, 40, 50, 80] {
            let sliced = run(off, 400, slice, &map);
            assert_eq!(sliced.airtime, whole.airtime, "{slice} ms slices");
            assert!(sliced.position.offset.distance(whole.position.offset) < 1e-3, "{slice} ms slices: {:?} against {:?}", sliced.position.offset, whole.position.offset);
        }
        let down = run(whole, 1008, 16, &map);
        assert_eq!((down.airtime, down.position.offset.y), (Air::Grounded, 0.0));
    }

    /// Over a crag, every tile of it full: a glide comes down on the rock
    /// wherever it meets it, and nothing there throws the body aside, sinks
    /// it in the rock or shuts it in.
    #[test]
    fn a_crag_is_come_down_on_and_walked_off() {
        let map = create_test_map();
        flat_ground(&map, 16);
        let rock = (0..common::TILE_SLOTS as usize).fold(common::Cover::NONE, |cover, k| cover.with_boulder(k)).with_rock(common::Rock::Shale);
        for q in -3i32..=3 {
            for r in -3i32..=3 {
                if (q + r).abs() <= 3 {
                    map.insert(Qrz { q, r, z: 0 }, EntityType::Decorator(Decorator { cover: rock, is_solid: false }));
                }
            }
        }
        for n in 0..96 {
            let heading = Heading::from_slot(n % 24);
            let mut input = MovementInput { heading, airtime: Air::Gliding, ..walking(heading, true) };
            input.position.offset = Vec3::new((n % 7) as f32 * 0.5 - 1.5, 2.0 + (n % 5) as f32 * 0.4, (n % 11) as f32 * 0.3 - 1.5);
            let farthest = MOVEMENT_SPEED * input.settings.share(Setting::GlidePace) * 16.0 + 1e-3;
            for tick in 0..500 {
                // Now and again it jumps, as one held against a taller rock does
                if tick % 60 == 59 && input.airtime == Air::Grounded {
                    input.airtime = press(input.airtime, None, None, &mut Status::default(), &mut Carry::default(), &input.settings);
                }
                let next = run(input, 16, 16, &map);
                let moved = next.position.offset.xz().distance(input.position.offset.xz());
                assert!(moved <= farthest, "start {n}, tick {tick}: thrown {moved} from {:?} to {:?}", input.position.offset, next.position.offset);
                input = next;
                if input.position.offset.xz().length() > 10.0 {
                    break;
                }
            }
            assert!(input.position.offset.xz().length() > 10.0, "start {n} never left the crag: {:?}", input.position.offset);
            let stood = run(MovementInput { course: None, airtime: Air::Falling(0), ..input }, 1600, 16, &map);
            assert_eq!((stood.airtime, stood.position.offset.y), (Air::Grounded, 0.0), "start {n}");
        }
    }
    /// Pressed in between two circles that overlap, a walker stands in the
    /// corner between them or goes round the one it is not held by, never
    /// into either, the same however the time is sliced.
    #[test]
    fn a_walk_between_two_circles_is_never_carried_into_one() {
        let map = create_test_map();
        flat_ground(&map, 8);
        let keeps = [(Vec2::new(-0.7, -3.0), 0.8 + WALKER_RADIUS), (Vec2::new(0.6, -3.3), 0.6 + WALKER_RADIUS)];
        map.set_solids((0, 0), &keeps.map(|(centre, keep)| (centre, keep - WALKER_RADIUS, 2.0)));
        for slot in [21, 22, 23, 0, 1, 2, 3] {
            for x in -8..=8 {
                let mut input = MovementInput { heading: Heading::from_slot(slot), ..walking_from(Vec2::new(x as f32 * 0.25, 0.0)) };
                let whole = run(input, 1600, 1600, &map);
                for tick in 0..100 {
                    let next = run(input, 16, 16, &map);
                    let (from, to) = (input.position.offset.xz(), next.position.offset.xz());
                    assert!(from.distance(to) <= MOVEMENT_SPEED * 16.0 + 1e-3, "slot {slot}, x {x}, tick {tick}: thrown from {from:?} to {to:?}");
                    assert!(keeps.iter().all(|(centre, keep)| to.distance(*centre) >= keep - 1e-3), "slot {slot}, x {x}, tick {tick}: in it at {to:?}");
                    input = next;
                }
                assert!(input.position.offset.distance(whole.position.offset) < 5e-3, "slot {slot}, x {x}: {:?} sliced against {:?}", input.position.offset, whole.position.offset);
            }
        }
    }

    /// Over ground of every kind of edge, water and trees and boulders among
    /// it, a body walking, jumping, falling and gliding every way comes to
    /// the same place at the same moment however the time is sliced.
    #[test]
    fn whatever_it_meets_a_body_comes_to_the_same_place_however_the_time_is_sliced() {
        for salt in 0..4 {
            comes_to_the_same_place(&rough(12, salt), salt);
        }
    }

    /// Rough country `radius` tiles about the middle: ledges, cliffs, trees,
    /// boulders and water, its cliffs' corners bent but under the first
    /// `salt`.
    fn rough(radius: i32, salt: i32) -> Map {
        let map = create_test_map();
        const SALTS: i32 = 10;
        let drawn = |q: i32, r: i32, of: i32| drawn(q, r, of + SALTS * salt);
        for q in -radius..=radius {
            for r in -radius..=radius {
                let z = match drawn(q, r, 1) % 8 {
                    0 => 4,
                    1 | 2 => 2,
                    n => n % 2,
                };
                let cover = match drawn(q, r, 2) % 9 {
                    0 => common::Cover::NONE.with(0, common::Content::Pine),
                    1 => common::Cover::NONE.with(1, common::Content::Deciduous).with_boulder(0),
                    2 => common::Cover::NONE.with_boulder(0),
                    3 => common::Cover::NONE.with(0, common::Content::Pine).with(1, common::Content::Pine),
                    _ => common::Cover::NONE,
                };
                map.insert(Qrz { q, r, z }, EntityType::Decorator(Decorator { cover, is_solid: false }));
                if drawn(q, r, 3) % 7 == 0 {
                    map.set_water(Qrz { q, r, z }, Some(common::grid::Water::from(z + 2)));
                }
            }
        }
        if salt > 0 {
            bend(&map, Qrz { q: 0, r: 0, z: 0 }, radius, salt);
        }
        map
    }

    /// Where the walk numbered `n` starts on `map`, clear of what stands
    /// there as a body always is, and how: walking, jumping, falling or
    /// gliding.
    fn start_of(n: i32, map: &Map) -> MovementInput {
        let (q, r) = (drawn(n, 5, 4) % 9 - 4, drawn(n, 7, 5) % 9 - 4);
        let floor = map.get_by_qr(q, r).unwrap().0;
        let mut start = MovementInput { position: Position::at_tile(floor + Qrz::Z), draft: DRAFT, ..walking(Heading::from_slot((n % 24) as u8), true) };
        start.position.offset += Vec3::new(drawn(n, 1, 6) as f32 / 97.0 - 0.5, 0.0, drawn(n, 2, 7) as f32 / 97.0 - 0.5);
        if footprints(start.position.tile, start.position.tile, map).iter().any(|stands| stands.centre.distance(start.position.offset.xz()) < stands.radius + FACE_MARGIN) {
            return start_of(n + 1009, map);
        }
        start.airtime = match n % 4 {
            0 => Air::Grounded,
            1 => Air::Rising(JUMP_DURATION_MS),
            2 => Air::Falling(0),
            _ => Air::Gliding,
        };
        if n % 4 > 1 {
            start.position.offset.y += 1.0 + drawn(n, 3, 8) as f32 / 30.0;
        }
        start
    }

    /// Whether two are in the air alike: as long into the same fall, but for
    /// a millisecond. Where an edge or the ground lies on a whole one, which
    /// of the two either side it is come to on is rounding's to say.
    fn alike(a: Air, b: Air) -> bool {
        match (a, b) {
            (Air::Rising(a), Air::Rising(b)) | (Air::Falling(a), Air::Falling(b)) => a.abs_diff(b) <= 1,
            _ => a == b,
        }
    }

    /// Walks, jumps, falls and glides from places near the middle of `map`
    /// come to one place, whole or in slices.
    fn comes_to_the_same_place(map: &Map, salt: i32) {
        let (mut parted, mut all) = (Vec::new(), 0);
        for n in 0..200 {
            let start = start_of(n, map);
            let whole = run(start, 1000, 1000, map);
            for slice in [1, 8, 50, 125] {
                let sliced = run(start, 1000, slice, map);
                all += 1;
                let apart = sliced.position.offset.distance(whole.position.offset);
                if apart > 5e-3 || !alike(sliced.airtime, whole.airtime) {
                    parted.push((n, slice, apart, sliced.airtime, whole.airtime));
                }
            }
        }
        assert!(parted.is_empty(), "{} of {all} parted on the ground of {salt}: {:?}", parted.len(), &parted[..parted.len().min(12)]);
    }

    /// A ledge may refuse a body from one tile and let it on from the next,
    /// as from water beside it. Slid along it into that tile on a heading
    /// back into the first, a body goes on between the two, to the ledge's
    /// end and past it, and never hangs where they meet.
    #[test]
    fn a_body_two_tiles_send_into_each_other_goes_on() {
        let map = rough(12, 3);
        for n in [2015, 2471] {
            let start = start_of(n, &map);
            let whole = run(start, 1000, 1000, &map);
            let late = run(start, 900, 900, &map);
            assert!(whole.position.offset.xz().distance(late.position.offset.xz()) > 0.3, "{n} hangs at {:?}", whole.position);
            for slice in [1, 8, 50] {
                let sliced = run(start, 1000, slice, &map);
                assert!(sliced.position.offset.distance(whole.position.offset) < 5e-3, "{n} in {slice} ms slices comes to {:?} and not {:?}", sliced.position, whole.position);
            }
        }
    }

    /// On foot over rough country whose cliffs are bent, turning as it
    /// goes, a body stands on the ground wherever it comes to and never
    /// comes up a wall.
    #[test]
    fn a_bent_wall_is_never_walked_through() {
        for salt in 1..5 {
            let map = rough(12, salt);
            for n in 0..120 {
                let mut at = MovementInput { airtime: Air::Grounded, draft: f32::INFINITY, ..start_of(4 * n, &map) };
                for step in 0..150 {
                    if drawn(n, step, 9) < 12 {
                        at.heading = Heading::from_slot((drawn(n, step, 10) % 24) as u8);
                    }
                    let was = at.position;
                    at = carried(at, &calculate_movement(at, 16, &map));
                    let here = at.position.reached(&map);
                    let Some(floor) = map.stood(here) else { break };
                    let ground = surface_y_from(was.tile, at.position.offset.xz(), floor, &map);
                    assert!(at.position.offset.y > ground - 0.02, "walk {n} of {salt} stands {} under the ground of {here:?}", ground - at.position.offset.y);
                    let rose = at.position.offset.y - was.offset.y;
                    assert!(step == 0 || rose < 0.4, "walk {n} of {salt} came up {rose} in a step onto {here:?}");
                    at.position.rebase(here, &map);
                }
            }
        }
    }

    /// A straight cliff at any bearing, its corners bent to its line as the
    /// world's are, is slid along with no catch: pressed into it aslant, a
    /// walk goes on along it wherever it comes to it, and further than
    /// along one that keeps to the hexagons.
    #[test]
    fn a_bent_wall_is_slid_along_without_a_catch() {
        let mut shares = [0.0, 0.0];
        for turn in 0..36 {
            let north = Vec2::from_angle(turn as f32 * 10f32.to_radians());
            let along = north.perp();
            let off = 1.0 + turn as f32 * 0.05;
            let maps = [cliff_along(north, off, true), cliff_along(north, off, false)];
            for slot in 0..24 {
                let input = walking(Heading::from_slot(slot), true);
                let way = input.heading.to_world_dir();
                if way.dot(north) < 0.3 || way.dot(along).abs() < 0.6 {
                    continue;
                }
                let whole = 2000.0 * MOVEMENT_SPEED * way.dot(along).abs();
                let [bent, straight] = [0, 1].map(|k| calculate_movement(input, 2000, &maps[k]).position.offset.xz().dot(along) * way.dot(along).signum() / whole);
                assert!(bent > 0.4, "along a cliff facing {north}, heading {way}, it went {bent} of its way");
                (shares[0], shares[1]) = (shares[0] + bent, shares[1] + straight);
            }
        }
        assert!(shares[0] > shares[1], "{shares:?} of their ways along bent cliffs and straight");
    }

    /// Flat ground with a cliff over it from `off` out along `north`, its
    /// corners slid as near its straight line as they go where it is `bent`.
    fn cliff_along(north: Vec2, off: f32, bent: bool) -> Map {
        use common::corner::{parted, Bend, Bends, CORNER_NEIGHBOURS};
        const R: i32 = 16;
        let map = create_test_map();
        let middle = |(q, r): (i32, i32)| map.convert(Qrz { q, r, z: 0 }).xz();
        let level = |tile: (i32, i32)| if middle(tile).dot(north) > off { 9 } else { 0 };
        for q in -R..=R {
            for r in -R..=R {
                map.insert(Qrz { q, r, z: level((q, r)) }, EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false }));
                let bends = std::array::from_fn(|i| {
                    let about = [(0, 0), CORNER_NEIGHBOURS[i][0], CORNER_NEIGHBOURS[i][1]].map(|(dq, dr)| (q + dq, r + dr));
                    let Some(of) = parted(about.map(level)) else { return Bend::default() };
                    let from = middle(about[of]);
                    let out = about.iter().map(|&tile| middle(tile)).sum::<Vec2>() / 3.0 - from;
                    // How far out from the tile's middle the line is met.
                    let met = (off - from.dot(north)) / out.dot(north);
                    let met = if met > 0.0 { met - 1.0 } else { Bend::MOST };
                    Bend::slid(of, (met / Bend::MOST * Bend::STEPS as f32).round().clamp(-Bend::STEPS as f32, Bend::STEPS as f32) as i32)
                });
                if bent {
                    map.set_bends(q, r, Bends(bends));
                }
            }
        }
        map
    }

    /// Ground at 0 round the origin, and five levels up wherever `wall` says.
    fn walled(wall: impl Fn(i32, i32) -> bool) -> Map {
        let map = create_test_map();
        for q in -8..=8 {
            for r in -8..=8 {
                map.insert(Qrz { q, r, z: if wall(q, r) { 5 } else { 0 } }, EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false }));
            }
        }
        map
    }

    /// A skier facing east at the top of a hill that falls a level a tile for
    /// twenty tiles, then lies flat.
    fn skier(course: Option<Course>) -> (Map, MovementInput) {
        let map = Map::new(qrz::Map::new(HEX_RADIUS, RISE));
        for q in -4..=180 {
            for r in -100..=12 {
                map.insert(Qrz { q, r, z: -(q.clamp(0, 20)) }, EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: true }));
            }
        }
        let east = Heading::from_degrees(90.0);
        (map, MovementInput { course, collides: true, halts: true, momentum: Status { mounted: Some(mount::Kind::Skis), ..default() }.momentum(&Settings::default()), movement_speed: MOVEMENT_SPEED, position: Position::at_tile(Qrz { q: 1, r: 0, z: 0 }), ..walking(east, false) })
    }

    /// `input` run for `ms`, `slice` at a time.
    fn skis(map: &Map, mut input: MovementInput, ms: u16, slice: u16) -> MovementOutput {
        let mut left = ms;
        loop {
            let dt = left.min(slice);
            let out = advance(input, dt, map);
            left -= dt;
            if left == 0 {
                return out;
            }
            input = MovementInput { position: out.position, heading: out.heading, since_step_ms: out.since_step_ms, airtime: out.airtime, trunk: out.trunk, carry: out.carry, ..input };
        }
    }

    #[test]
    fn a_skier_gathers_speed_downhill_and_carries_it_over_the_flat() {
        let (map, input) = skier(None);
        let hill = skis(&map, input, 3500, 125);
        assert!(hill.airtime.grounded() && hill.carry.pace() > 1.5, "no key held, it runs down: {hill:?}");
        let flat = skis(&map, input, 7000, 125);
        assert!(flat.position.tile.q > 24 && flat.carry.pace() > 0.5, "and on over the flat: {flat:?}");
        let rest = skis(&map, input, 30_000, 125);
        assert_eq!(rest.carry.pace(), 0.0, "and comes to rest");
        let braked = skis(&map, MovementInput { course: Some(Course::BACK), ..input }, 3500, 125);
        assert_eq!(braked.position.tile, input.position.tile, "a brake holds it where it is");
    }

    #[test]
    fn a_skier_comes_to_one_place_however_its_time_is_sliced() {
        for (course, turn) in [(None, 0), (Some(Course::AHEAD), 0), (None, 1), (Some(Course::AHEAD), -1)] {
            let (map, input) = skier(course);
            let input = MovementInput { turn, ..input };
            let whole = skis(&map, input, 5000, 250);
            let place = |out: &MovementOutput| -> Vec3 { map.convert(out.position.tile) + out.position.offset };
            for slice in [1, 7, 16, 33, 125] {
                let sliced = skis(&map, input, 5000, slice);
                assert!(place(&whole).distance(place(&sliced)) < 0.02, "turn {turn} in {slice}: {} and {}", place(&whole), place(&sliced));
                assert!((whole.carry.pace() - sliced.carry.pace()).abs() < 1e-3);
            }
        }
    }

    #[test]
    fn a_skier_flies_as_fast_as_it_left_the_ground() {
        let (map, input) = skier(None);
        let hill = skis(&map, input, 2500, 125);
        let up = MovementInput { position: hill.position, carry: hill.carry, airtime: Air::Rising(JUMP_DURATION_MS), ..input };
        let aloft = skis(&map, up, 200, 125);
        assert!(aloft.airtime.airborne());
        assert_eq!(aloft.carry.pace(), hill.carry.pace());
    }

    /// A second press in the air has it on its skis at the speed it went, a
    /// horse's off a horse, with its jump as it was; a third has it off them.
    #[test]
    fn a_press_in_the_air_gets_on_skis_at_the_speed_it_went() {
        let settings = Settings::default();
        let horse = settings.share(Setting::MountedPace);
        for (mounted, course, pace) in [(None, Some(Course::AHEAD), 1.0), (Some(Kind::Horse), Some(Course::AHEAD), horse), (None, None, 0.0), (Some(Kind::Horse), Some(Course::BACK), 0.0)] {
            for air in [Air::Rising(100), Air::Falling(200), Air::Falling(-300)] {
                let (mut status, mut carry) = (Status { mounted, second: Kind::Skis, ..default() }, Carry::default());
                assert_eq!(press(air, course, None, &mut status, &mut carry, &settings), air);
                assert_eq!((status.mounted, carry.pace()), (Some(Kind::Skis), pace));
                assert_eq!(press(air, course, None, &mut status, &mut carry, &settings), air);
                assert_eq!(status.mounted, None);
            }
        }
    }

    /// Skis come off on ground that is not snow, on water and under rock, and
    /// in the air stay on over any; a horse is ridden on over all of it.
    #[test]
    fn skis_come_off_where_there_is_no_snow() {
        let (map, _) = skier(None);
        let floor = Qrz { q: 1, r: 0, z: -1 };
        let after = |kind: Kind, airtime: Air, snow: i32| {
            let mut status = Status { mounted: Some(kind), ..default() };
            let out = MovementOutput { position: Position::at_tile(floor + Qrz::Z), heading: Heading::NORTH, since_step_ms: 0, airtime, trunk: 0.0, sprint_ms: 0, carry: default(), fell_ms: 0 };
            settle(&mut status, &out, snow, &map);
            status.mounted
        };
        assert_eq!(after(Kind::Skis, Air::Grounded, floor.z - 1), Some(Kind::Skis));
        assert_eq!(after(Kind::Skis, Air::Grounded, floor.z), None);
        assert_eq!(after(Kind::Skis, Air::Falling(100), i32::MAX), Some(Kind::Skis));
        assert_eq!(after(Kind::Horse, Air::Grounded, i32::MAX), Some(Kind::Horse));
        map.set_water(floor, Some(common::grid::Water::still(common::grid::Ground::level(floor.z + 1))));
        assert_eq!(after(Kind::Skis, Air::Grounded, floor.z - 1), None);
    }

    /// A skier facing east at a horse's pace on the flat, which `lies` goes on
    /// from at the tenth tile.
    fn runs_onto(lies: impl Fn(i32) -> i32, carry: Carry) -> (Map, MovementInput) {
        let (_, input) = skier(None);
        let map = Map::new(qrz::Map::new(HEX_RADIUS, RISE));
        for q in -4..=80 {
            for r in -50..=12 {
                map.insert(Qrz { q, r, z: lies((q - 10).max(0)) }, EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: true }));
            }
        }
        (map, MovementInput { position: Position::at_tile(Qrz { q: 1, r: 0, z: 1 }), carry, ..input })
    }

    /// Milliseconds it is off the ground over `ms`, and the highest it comes
    /// over where it set out, in levels.
    fn off_the_ground(map: &Map, mut input: MovementInput, ms: u32) -> (u32, f32) {
        let start: Vec3 = map.convert(input.position.tile);
        let (mut aloft, mut top) = (0, 0.0f32);
        for _ in 0..ms / 25 {
            let out = advance(input, 25, map);
            aloft += out.airtime.airborne() as u32 * 25;
            let at: Vec3 = map.convert(out.position.tile);
            top = top.max((at.y + out.position.offset.y - start.y) / RISE);
            input = MovementInput { position: out.position, airtime: out.airtime, heading: out.heading, since_step_ms: out.since_step_ms, carry: out.carry, ..input };
        }
        (aloft, top)
    }

    #[test]
    fn a_skier_flies_off_an_edge_it_comes_over_fast() {
        let (slope, ramp) = (|x: i32| -x, |x: i32| if x <= 5 { x } else { 0 });
        let (map, fast) = runs_onto(slope, Carry::at(250));
        let (for_ms, _) = off_the_ground(&map, fast, 2500);
        assert!(for_ms > 300, "from the flat onto a slope it flies {for_ms} ms");
        let (_, slow) = runs_onto(slope, Carry::at(60));
        assert_eq!(off_the_ground(&map, slow, 4000).0, 0, "slowly it goes over the edge on its skis");
        let (_, on_foot) = runs_onto(slope, Carry::default());
        assert_eq!(off_the_ground(&map, MovementInput { momentum: None, course: Some(Course::AHEAD), pace: 2.5, ..on_foot }, 2500).0, 0, "and one with no momentum always");
        let (map, up) = runs_onto(ramp, Carry::at(330));
        let (for_ms, top) = off_the_ground(&map, up, 2500);
        assert!(for_ms > 300 && top > 6.0, "off a ramp of five levels it flies {for_ms} ms and comes to {top}");
    }

    /// Skis come down at the speed the slope makes of the fall: from the same
    /// drop, faster on a slope than on the flat.
    #[test]
    fn a_skier_lands_faster_down_a_slope_than_on_the_flat() {
        let after = |lies: fn(i32) -> i32| {
            let (map, input) = runs_onto(lies, Carry::at(150));
            let mut input = MovementInput { airtime: Air::Falling(0), position: Position { tile: Qrz { q: 14, r: 0, z: 1 }, offset: Vec3::Y * 8.0 * RISE }, ..input };
            loop {
                let out = advance(input, 25, &map);
                if out.airtime.grounded() {
                    return out.carry.pace();
                }
                input = MovementInput { position: out.position, airtime: out.airtime, carry: out.carry, ..input };
            }
        };
        let (slope, flat) = (after(|x| -x), after(|_| 0));
        assert!(slope > 1.6 && flat < 1.5 && flat > 0.8, "down a slope {slope}, on the flat {flat}");
    }

    /// A jump off a ramp goes higher than one off the flat, and one pressed as
    /// the ground has just gone is a jump and not its skis taken off.
    #[test]
    fn a_jump_takes_up_the_ramp_and_waits_for_no_edge() {
        let settings = Settings::default();
        let top = |lies: fn(i32) -> i32, most: i32| {
            let mut settings = Settings::default();
            settings.set(Setting::SkiRamp, most);
            let (map, input) = runs_onto(lies, Carry::at(250));
            let mut input = MovementInput { momentum: Status { mounted: Some(Kind::Skis), ..default() }.momentum(&settings), settings, ..input };
            let mut from = None;
            for _ in 0..200 {
                let at: Vec3 = map.convert(input.position.tile);
                let y = at.y + input.position.offset.y;
                if input.airtime == Air::Grounded && from.is_none() && input.position.tile.q >= 13 {
                    input.airtime = jump(Crouch { ms: 40, pace: 30 }, JUMP_DURATION_MS);
                    from = Some((y, y));
                }
                from = from.map(|(start, top): (f32, f32)| (start, top.max(y)));
                let out = advance(input, 16, &map);
                input = MovementInput { position: out.position, airtime: out.airtime, carry: out.carry, ..input };
                // On up the ramp once it is down is no part of the jump
                if from.is_some() && input.airtime == Air::Grounded { break }
            }
            from.map(|(start, top)| top - start).unwrap()
        };
        let (ramp, flat) = (top(|x| x.min(9), Setting::SkiRamp.default()), top(|_| 0, Setting::SkiRamp.default()));
        assert!(ramp > flat + RISE, "off a ramp {ramp}, off the flat {flat}");
        let (least, most) = (top(|x| x.min(9), 0), top(|x| x.min(9), Setting::SkiRamp.range().1));
        assert!(least < ramp && ramp <= most, "by as much as is set: {least}, {ramp}, {most}, off the flat {flat}");
        assert!(most < common::grid::HEADROOM as f32 * RISE, "and under any roof whatever is set: {most}");

        let skis = || Status { mounted: Some(Kind::Skis), second: Kind::Skis, ..default() };
        let (mut status, mut carry) = (skis(), Carry::at(200).slips(skis().momentum(&settings).unwrap()));
        assert_eq!(press(Air::Falling(30), None, None, &mut status, &mut carry, &settings), Air::Rising(JUMP_DURATION_MS));
        assert_eq!(status, skis());
        let mut never = Settings::default();
        never.set(Setting::SkiLate, 0);
        let (mut off, mut late) = (skis(), Carry::at(200).slips(skis().momentum(&never).unwrap()));
        press(Air::Falling(30), None, None, &mut off, &mut late, &never);
        assert_eq!(off.mounted, None, "nor is any press late where no time is set for it");
        press(Air::Rising(200), None, None, &mut status, &mut carry, &settings);
        assert_eq!(status.mounted, None, "a press after that has them off");
    }

    /// A wall takes a skier's speed, met head on.
    #[test]
    fn a_wall_stops_a_skier() {
        let (map, input) = skier(None);
        for r in -100..=12 {
            map.remove(Qrz { q: 12, r, z: -12 });
            map.insert(Qrz { q: 12, r, z: 0 }, EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: true }));
        }
        let out = skis(&map, input, 8000, 125);
        assert!(out.position.tile.q < 12 && out.carry.pace() < 0.15, "{out:?}");
    }

    /// A body on four legs, on the ground at `at`, facing `heading`.
    fn four_legged(at: Vec2, heading: Heading, moving: bool) -> MovementInput {
        let position = Position { offset: Vec3::new(at.x, 0.0, at.y), ..Position::at_tile(Qrz { q: 0, r: 0, z: 1 }) };
        MovementInput { position, frame: common::body::frame("horse"), ..walking(heading, moving) }
    }

    /// Whether its nose is over the tiles a wall stands on.
    fn nose_in(input: &MovementInput, map: &Map) -> bool {
        let nose = input.position.offset.xz() + input.heading.to_world_dir() * NOSE;
        map.stood(map.tile_at(input.position.tile, Vec3::new(nose.x, input.position.offset.y, nose.y))).is_some_and(|floor| floor.z > 0)
    }

    /// Whatever way it runs at a cliff, straight, bent or a corner, it is
    /// held with its nose out of it, slides on where the cliff lets it, and
    /// comes to the same place however the time is sliced.
    #[test]
    fn a_nose_stays_out_of_a_cliff() {
        for wall in [(|q, _| q >= 2) as fn(i32, i32) -> bool, |q, r| q >= 2 || r >= 2, |q, r| q + r / 2 >= 2] {
            let map = walled(wall);
            for slot in 0..crate::components::heading::HEADING_SLOTS {
                // Off the middle: dead on a point of rock it goes round
                // either way, or stands, as the slices round.
                let start = four_legged(Vec2::new(0.11, 0.07), Heading::from_slot(slot), true);
                let mut at = start;
                for tick in 0..120 {
                    at = run(at, 16, 16, &map);
                    assert!(!nose_in(&at, &map), "slot {slot}, tick {tick}: at {:?}", at.position.offset);
                }
                let (fine, coarse) = (run(start, 480, 5, &map), run(start, 480, 120, &map));
                assert!(fine.position.offset.distance(coarse.position.offset) < 1e-2, "slot {slot}: {:?} and {:?}", fine.position.offset, coarse.position.offset);
            }
        }
    }

    /// A way one tile wide between cliffs lets it through, as it does a
    /// body with nothing ahead of it.
    #[test]
    fn a_nose_goes_down_a_way_a_tile_wide() {
        let map = walled(|q, _| q != 0);
        let long = run(four_legged(Vec2::ZERO, Heading::NORTH, true), 1000, 16, &map).position.offset;
        let short = run(MovementInput { frame: None, ..four_legged(Vec2::ZERO, Heading::NORTH, true) }, 1000, 16, &map).position.offset;
        assert!(long.distance(short) < 1e-3 && long.xz().length() > 5.0, "{long:?} and {short:?}");
    }

    /// Turned into a cliff it stands beside, it steps back until its nose is
    /// clear, standing or not; and off no edge behind it.
    #[test]
    fn a_nose_turned_into_a_cliff_steps_back() {
        let map = walled(|q, _| q >= 1);
        let east = Heading::from_degrees(90.0);
        for moving in [false, true] {
            let input = four_legged(Vec2::new(0.6, 0.0), east, moving);
            assert!(nose_in(&input, &map));
            let out = run(input, 800, 16, &map);
            assert!(!nose_in(&out, &map), "moving {moving}: {:?}", out.position.offset);
            let on = run(out, 400, 16, &map);
            assert!(on.position.offset.distance(out.position.offset) < 0.02, "it stands there, and does not shake");
        }

        // Behind it the ground falls away at once
        let brink = walled(|q, _| q >= 1);
        for r in -8..=8 {
            for q in -8..=-1 {
                brink.remove(Qrz { q, r, z: 0 });
                brink.insert(Qrz { q, r, z: -6 }, EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false }));
            }
        }
        let at = four_legged(Vec2::new(0.5, 0.0), Heading::from_degrees(90.0), false);
        assert!(run(at, 1500, 16, &brink).airtime.grounded(), "it backed off the edge");
    }

    /// Whatever way it backs at a cliff its rear is held out of it, it slides
    /// on where the cliff lets it, and it comes to the same place however the
    /// time is sliced.
    #[test]
    fn a_rear_stays_out_of_a_cliff() {
        let rear = common::body::frame("horse").unwrap().rear;
        for wall in [(|q, _| q >= 3) as fn(i32, i32) -> bool, |q, r| q >= 3 || r >= 3, |q, r| q + r / 2 >= 3] {
            let map = walled(wall);
            let rear_in = |at: &MovementInput| {
                let rear = at.position.offset.xz() - world_dir(at.trunk) * rear;
                map.stood(map.tile_at(at.position.tile, Vec3::new(rear.x, at.position.offset.y, rear.y))).is_some_and(|floor| floor.z > 0)
            };
            let (mut held, mut slid) = (0, 0);
            for slot in 0..crate::components::heading::HEADING_SLOTS {
                let start = MovementInput { course: Some(Course::BACK), movement_speed: 2.0 * MOVEMENT_SPEED, ..four_legged(Vec2::new(0.11, 0.07), Heading::from_slot(slot), true) };
                let mut at = start;
                for tick in 0..90 {
                    let before = at.position.offset;
                    at = run(at, 16, 16, &map);
                    assert!(!rear_in(&at), "slot {slot}, tick {tick}: at {:?}", at.position.offset);
                    let went = at.position.offset.distance(before);
                    held += (went < 1e-4) as u32;
                    slid += (went > 1e-3 && went < 0.9 * 16.0 * at.movement_speed * BACK_PACE) as u32;
                }
                let (fine, coarse) = (run(start, 480, 5, &map), run(start, 480, 120, &map));
                assert!(fine.position.offset.distance(coarse.position.offset) < 1e-2, "slot {slot}: {:?} and {:?}", fine.position.offset, coarse.position.offset);
            }
            assert!(held > 0 && slid > 0, "held {held} ticks and slid {slid}");
        }
    }

    /// Turned across a way narrower than it is long, it stands with its nose
    /// in one side and its rear against the other, whatever it holds, and
    /// goes on once it is turned back along it.
    #[test]
    fn a_body_across_a_way_narrower_than_itself_stands() {
        let map = walled(|q, _| q != 0);
        for slot in [5, 6, 7] {
            for course in [None, Some(Course::AHEAD), Some(Course::BACK)] {
                let across = MovementInput { course, ..four_legged(Vec2::new(0.3, 0.0), Heading::from_slot(slot), false) };
                assert!(nose_in(&across, &map));
                let stood = run(across, 1600, 16, &map);
                assert!(stood.position.offset.distance(across.position.offset) < 0.5, "it slid to {:?}", stood.position.offset);
                let out = run(MovementInput { heading: Heading::NORTH, course: Some(Course::AHEAD), ..stood }, 800, 16, &map);
                assert!(out.position.offset.z < stood.position.offset.z - 3.0, "and is stuck there");
            }
        }
    }

    /// A horse running east off a ledge four levels high.
    fn off_a_ledge() -> (Map, MovementInput) {
        let (map, start) = ledge();
        (map, MovementInput { frame: common::body::frame("horse"), movement_speed: 2.0 * MOVEMENT_SPEED, ..start })
    }

    /// Its hind legs hold it up, level, as far past an edge as they are
    /// behind its position; there it falls, on the same moment however the
    /// time is sliced.
    #[test]
    fn a_body_is_held_up_by_its_hind_legs() {
        let (map, start) = off_a_ledge();
        let left = |frame: Option<Frame>| {
            let mut at = MovementInput { frame, ..start };
            while at.airtime.held_up() {
                let out = calculate_movement(at, 1, &map);
                if out.airtime.held_up() {
                    assert!(out.position.offset.y.abs() < 1e-3, "it stands level: {:?}", out.position.offset);
                }
                at = MovementInput { airtime: out.airtime, ..carried(at, &out) };
            }
            at.position.offset.xz().dot(start.heading.to_world_dir())
        };
        let further = left(start.frame) - left(None);
        let hind = start.frame.unwrap().hind();
        assert!((further - hind).abs() < 0.05, "it stood {further} further out, its hind legs {hind} behind");
        let whole = run(start, 480, 480, &map);
        assert!(matches!(whole.airtime, Air::Falling(age) if age > 0), "{:?}", whole.airtime);
        for slice in [1, 16, 40, 120] {
            let sliced = run(start, 480, slice, &map);
            assert_eq!(sliced.airtime, whole.airtime, "{slice} ms slices");
            assert!(sliced.position.offset.distance(whole.position.offset) < 1e-3, "{slice} ms slices: {:?} against {:?}", sliced.position.offset, whole.position.offset);
        }
    }

    /// Stood with its forelegs out over an edge, whichever way that lies and
    /// however it came there.
    fn hanging() -> (Map, MovementInput) {
        let (map, mut at) = off_a_ledge();
        while !hangs(at.position, at.trunk, at.frame, at.draft, &map) {
            at = run(at, 1, 1, &map);
        }
        at = run(at, 16, 16, &map);
        assert!(at.airtime == Air::Grounded && hangs(at.position, at.trunk, at.frame, at.draft, &map));
        (map, at)
    }

    /// With its forelegs out over an edge it stands there, jumps as from the
    /// edge, at a run or on the spot, comes down on its hind legs again from
    /// the one on the spot, and backs onto the ledge.
    #[test]
    fn a_body_hanging_over_an_edge_stands_jumps_and_backs_off_it() {
        let (map, at) = hanging();
        let rider = Status { mounted: Some(mount::Kind::Horse), ..Default::default() };
        let still = MovementInput { course: None, ..at };
        let stood = run(still, 1000, 16, &map);
        assert_eq!((stood.airtime, stood.position), (Air::Grounded, at.position));

        let pressed = press(Air::Grounded, None, None, &mut rider.clone(), &mut Carry::default(), &at.settings);
        assert!(matches!(pressed, Air::Crouching { .. }), "a press there jumps, and opens no glider");
        let top = |input: MovementInput| (0..40).fold((input, 0f32), |(at, top), _| { let at = run(at, 16, 16, &map); (at, top.max(at.position.offset.y)) });
        let (gone, ran) = top(MovementInput { airtime: pressed, ..at });
        assert!(ran > 0.95 * rise(JUMP_DURATION_MS as f32) && gone.position.offset.x > 3.0, "at a run it rose {ran}, to {:?}", gone.position.offset);
        for slice in [16, 40, 120] {
            let (down, rose) = top(MovementInput { airtime: pressed, ..still });
            let sliced = run(MovementInput { airtime: pressed, ..still }, 1200, slice, &map);
            assert!(rose > 0.95 * rise(JUMP_DURATION_MS as f32), "on the spot it rose {rose}");
            assert_eq!(sliced.airtime, Air::Grounded, "{slice} ms slices");
            assert!(sliced.position.offset.distance(at.position.offset) < 1e-2 && down.position.offset.distance(at.position.offset) < 3.2, "and comes down where it stood: {:?}", sliced.position.offset);
        }

        let backed = run(MovementInput { course: Some(Course::BACK), ..at }, 480, 16, &map);
        assert_eq!(backed.airtime, Air::Grounded);
        assert!(backed.position.offset.x < at.position.offset.x - 1.0 && backed.position.offset.y.abs() < 1e-3, "{:?}", backed.position.offset);
        assert!(!hangs(backed.position, backed.trunk, backed.frame, backed.draft, &map));
    }

    /// Bent no further than it bends, whichever way round it is turned and
    /// however far at once; straight once it has gone a few lengths, ahead or
    /// back, or stood a while; and the same however the time is sliced.
    #[test]
    fn a_trunk_comes_after_its_head() {
        let frame = common::body::frame("horse").unwrap();
        let after = |facing: f32, moved: f32, ms: f32| trailed(0.0, facing, moved, ms, Some(&frame));
        assert_eq!(trailed(0.0, 1.0, 0.0, 0.0, None), 1.0, "on two legs there is none");
        for facing in [-3.0, -1.0, 0.2, 2.0, 3.1] {
            assert!(short_way(facing - after(facing, 0.0, 0.0)).abs() <= frame.bends + 1e-5, "{facing}");
            for (moved, ms) in [(6.0 * frame.hips, 0.0), (0.0, frame.bends / COMES_ROUND)] {
                assert!(short_way(facing - after(facing, moved, ms)).abs() < 0.01);
            }
            for (moved, ms) in [(0.5, 0.0), (0.0, 100.0), (0.5, 100.0)] {
                let parts = (0..10).fold(0.0, |trunk, _| trailed(trunk, facing, moved / 10.0, ms / 10.0, Some(&frame)));
                assert!(short_way(after(facing, moved, ms) - parts).abs() < 1e-4);
            }
        }
    }

    /// Wherever a person or a horse comes to at a cliff, bent or straight, on
    /// any way, its rear bent aside from a turn or not, it is drawn with its
    /// whole width out of it, and where there is no rock near, where it is.
    #[test]
    fn a_body_is_drawn_clear_of_rock() {
        let frame = common::body::frame("horse").unwrap();
        for bent in [false, true] {
            for turn in 0..12 {
                let north = Vec2::from_angle(turn as f32 * 30f32.to_radians() + 0.05);
                let map = cliff_along(north, 6.0, bent);
                for slot in (0..crate::components::heading::HEADING_SLOTS).step_by(2) {
                    let heading = Heading::from_slot(slot);
                    for (four, course, aside) in [(false, Course::AHEAD, 0.0), (true, Course::AHEAD, 0.0), (true, Course::BACK, 0.0), (true, Course::BACK, 0.4)] {
                        let start = four_legged(Vec2::new(0.11, 0.07), heading, true);
                        let mut at = MovementInput { frame: start.frame.filter(|_| four), course: Some(course), trunk: heading.radians() + aside, ..start };
                        let radius = common::body::radius(if four { "horse" } else { "player" });
                        for tick in 0..160 {
                            at = run(at, 16, 16, &map);
                            let ends = [Vec2::ZERO, heading.to_world_dir() * (NOSE - radius), -world_dir(at.trunk) * (frame.rear - radius)];
                            let rounds = &ends[..if four { 3 } else { 1 }];
                            let out = room(at.position.tile, at.position.offset, rounds, radius, at.draft, &map);
                            if tick == 0 {
                                assert_eq!(out, Vec2::ZERO, "with none near it is where it is");
                            }
                            let inside = |p: Vec2| map.stood(map.tile_at(at.position.tile, Vec3::new(p.x, at.position.offset.y, p.y))).is_some_and(|floor| floor.z > 0);
                            for &round in rounds {
                                let middle = at.position.offset.xz() + out + round;
                                let deep = (0..24).any(|n| inside(middle + Vec2::from_angle(n as f32 * 15f32.to_radians()) * (radius - 0.03)));
                                assert!(!deep, "bent {bent}, facing {slot}, {course:?}, four {four}, tick {tick}: in rock at {middle}, moved {out}");
                            }
                        }
                    }
                }
            }
        }
    }

    /// In a way narrower than it is wide it is drawn in the middle of it.
    #[test]
    fn a_body_with_no_room_is_drawn_between() {
        let map = walled(|q, r| (q, r) == (1, -1) || (q, r) == (-1, 1));
        let at = Vec3::new(0.05, 0.0, -0.03);
        let tile = Qrz { q: 0, r: 0, z: 1 };
        let out = room(tile, at, &[Vec2::ZERO], 1.2, f32::INFINITY, &map);
        assert!((at.xz() + out).dot(map.convert(Qrz { q: 1, r: -1, z: 0 }).xz().normalize()).abs() < 0.03, "{out}");
        assert_eq!(room(tile, Vec3::Y * 20.0, &[Vec2::ZERO], 1.2, f32::INFINITY, &map), Vec2::ZERO, "over it there is no rock");
    }

    /// Ground eight tiles about the origin, each tile's level and what stands
    /// on it as `lies` says, and one as long as the salamander on it at `q`,
    /// `off` the middle of its tile, going east at its own speed.
    fn clinging(lies: impl Fn(i32) -> (i32, common::Cover), q: i32, off: f32) -> (Map, MovementInput) {
        let map = Map::new(qrz::Map::new(common::grid::HEX_RADIUS, RISE));
        for (q, r) in (-8..=8).flat_map(|q| (-8..=8).map(move |r| (q, r))) {
            let (z, cover) = lies(q);
            map.insert(Qrz { q, r, z }, EntityType::Decorator(Decorator { cover, is_solid: true }));
        }
        let tile = map.get_by_qr(q, 0).unwrap().0 + Qrz::Z;
        let position = Position::new(tile, Vec3::new(0.0, 0.0, off));
        let input = MovementInput { position, frame: common::body::frame("salamander"), movement_speed: 0.004, collides: false, ..walking(Heading::from_hex(Qrz { q: 1, r: 0, z: 0 }), true) };
        (map, input)
    }

    /// `input` carried on `ms` milliseconds in slices of `slice`, each from
    /// the tile the last came to, `each` told of every one.
    fn carried_on(mut input: MovementInput, ms: i32, slice: i16, map: &Map, mut each: impl FnMut(&MovementInput)) -> MovementInput {
        for _ in 0..ms / slice as i32 {
            let out = advance(input, slice as u16, map);
            input = MovementInput { airtime: out.airtime, ..carried(input, &out) };
            each(&input);
        }
        input
    }

    /// Where it is: how far along the row of tiles it goes over, and how high.
    fn stands(input: &MovementInput, map: &Map) -> (f32, f32) {
        let at = map.convert(input.position.tile) + input.position.offset;
        (at.xz().dot(Heading::from_hex(Qrz { q: 1, r: 0, z: 0 }).to_world_dir()), at.y)
    }

    fn a_blockade() -> common::Cover {
        common::building::Construct { kind: common::building::Kind::Blockade, of: common::Material::Hardwood }.raised(common::Cover::NONE).unwrap()
    }

    /// Up a ledge and down one, as high as it slinks, and over a
    /// blockade, from a ledge or from its foot, a long body goes at its pace,
    /// the height on its way as any of it, and never leaves the ground. What
    /// is higher stops it.
    #[test]
    fn a_long_body_goes_over_ledges_and_blockades_at_its_pace() {
        let bare = common::Cover::NONE;
        for (up, over, height) in [(2, 0, bare), (4, 0, bare), (-2, 0, bare), (-3, 0, bare), (0, 0, a_blockade()), (0, 2, a_blockade()), (-3, 0, a_blockade())].map(|(up, over, cover)| (up, over, cover)) {
            // From q = 1 on, past the tile there, the ground stands `over`
            let level = move |q: i32| match q { ..=0 => 0, 1 => up, _ if height == common::Cover::NONE => up, _ => over + up };
            let (map, input) = clinging(move |q| (level(q), if q == 1 { height } else { common::Cover::NONE }), -1, 0.1);
            let start = stands(&input, &map);
            let mut last = start;
            let (mut gone, mut ms) = (0.0, 0);
            let end = carried_on(input, 6000, 5, &map, |at| {
                let now = stands(at, &map);
                assert!(at.airtime.grounded() || now.0 > 12.0, "{up} up it is off the ground at {now:?}");
                if now.0 < start.0 + 6.0 {
                    let went = (now.0 - last.0).abs() + (now.1 - last.1).abs();
                    assert!(went < 5.0 * 0.004 + 3.0 * FACE_MARGIN, "{up} up it went {went} in one slice, to {now:?}");
                    (gone, ms) = (gone + went, ms + 5);
                }
                last = now;
            });
            let (x, _) = stands(&end, &map);
            assert!(x > start.0 + 6.0, "{up} up, and {over} on, it came only {}", x - start.0);
            assert!((gone / ms as f32 - 0.004).abs() < 0.0002, "{up} up its pace was {}", gone / ms as f32);
        }
        for level in [5, 6] {
            let (map, input) = clinging(|q| (if q >= 1 { level } else { 0 }, bare), -1, 0.1);
            let end = carried_on(input, 6000, 25, &map, |at| assert!(at.airtime.grounded()));
            assert!(end.position.tile.q == 0 && end.position.offset.y.abs() < 0.01, "up {level} it came to {:?}", end.position);
        }
    }

    /// However its time is sliced it comes to the same place, on a face too.
    #[test]
    fn a_long_body_on_a_face_is_independent_of_partition() {
        for (level, cover) in [(3, common::Cover::NONE), (-3, common::Cover::NONE), (0, a_blockade())] {
            let (map, input) = clinging(move |q| (if q >= 1 { level } else { 0 }, if q == 1 { cover } else { common::Cover::NONE }), 0, -0.2);
            for ms in (125..2500).step_by(125) {
                let of = |slice: i16| {
                    let end = carried_on(input, ms, slice, &map, |_| {});
                    let (x, y) = stands(&end, &map);
                    Vec2::new(x, y)
                };
                let (one, five, tick) = (of(1), of(5), of(125));
                assert!(one.distance(five) < 0.012 && one.distance(tick) < 0.012, "{level} up, {ms} ms on: {one}, {five}, {tick}");
            }
        }
    }

    /// Part of the way up it stops where it is told to, goes down again as it
    /// is turned round, or backs, and is kept off the top by a foe there.
    #[test]
    fn a_long_body_stops_and_turns_back_on_a_face() {
        let (map, input) = clinging(|q| (if q >= 1 { 3 } else { 0 }, common::Cover::NONE), 0, 0.0);
        let mut at = input;
        while stands(&at, &map).1 < 2.5 * RISE {
            at = carried_on(at, 5, 5, &map, |_| {});
        }
        let stood = carried_on(MovementInput { course: None, ..at }, 1000, 50, &map, |_| {});
        assert_eq!(stood.position, at.position, "it stands on the face");
        assert!(stood.airtime.grounded());
        for turned in [
            MovementInput { heading: at.heading.reversed(), ..at },
            MovementInput { course: Some(Course::BACK), ..at },
        ] {
            let end = carried_on(turned, 2500, 25, &map, |at| assert!(at.airtime.grounded()));
            let (x, y) = stands(&end, &map);
            assert!((y - RISE).abs() < 0.01 && x < stands(&at, &map).0 - 0.5, "it came to {x}, {y}");
        }
        let foe = Qrz { q: 1, r: 0, z: 4 };
        let end = carried_on(MovementInput { shut: Shut::of(foe, [foe]), ..at }, 2500, 25, &map, |at| assert!(at.airtime.grounded()));
        assert_eq!(end.position, at.position, "a foe stands on top");
    }

    /// Only a body lower than half as high as its legs are apart slinks, and
    /// that is every body longer than a tile, which alone is drawn as one.
    #[test]
    fn the_long_and_low_slink() {
        for (stem, _) in common::body::FRAMES {
            let frame = common::body::frame(stem).unwrap();
            assert_eq!(clings(Some(&frame)), ["axolotl", "sailback", "salamander"].contains(stem), "{stem} stands {} high, its legs {} apart", frame.height, frame.hips);
            assert_eq!(clings(Some(&frame)), crate::components::behind::is_long(frame.rear), "{stem}");
        }
    }

    /// What crosses a gap `wide` tiles of ground `deep` levels under what is
    /// before it, to ground `up` over that.
    fn crosses(climb: Climb, wide: i32, deep: i32, up: i32) -> bool {
        let (map, _) = clinging(move |q| (match q { ..=0 => 0, q if q <= wide => -deep, _ => up }, common::Cover::NONE), 0, 0.0);
        let from = map.get_by_qr(0, 0).unwrap().0;
        climb.crosses(&map, from).into_iter().any(|to| (to.q, to.r) == (wide + 1, 0))
    }

    /// A jump carries a body over a gap a tile wide, however deep, to ground
    /// no further up than it comes down on there, and the slower the lower. A
    /// long body strides over one only where it cannot slink through: too deep
    /// for it, or too narrow to come round in; and over none so wide that more
    /// of it would hang than lie.
    #[test]
    fn a_gap_is_leapt_or_stridden_over_by_what_can() {
        let leaps = |climb: Climb, speed: f32| climb.by(None, speed);
        for deep in [2, 3, 9, 40] {
            assert!(crosses(leaps(Climb::BOUND, MOVEMENT_SPEED), 1, deep, 0) && crosses(leaps(Climb::JUMP, MOVEMENT_SPEED), 1, deep, 0), "{deep} deep");
            assert!(!crosses(leaps(Climb::BOUND, MOVEMENT_SPEED), 2, deep, 0) && !crosses(Climb::BOUND, 1, deep, 0));
        }
        assert!(!crosses(leaps(Climb::BOUND, MOVEMENT_SPEED), 1, 1, 0), "a step down is no gap");
        let highest = |climb: Climb, speed: f32| (0..=5).rev().find(|&up| crosses(leaps(climb, speed), 1, 9, up));
        assert!(highest(Climb::BOUND, MOVEMENT_SPEED) > highest(Climb::JUMP, MOVEMENT_SPEED), "by the higher jump");
        assert!(highest(Climb::BOUND, MOVEMENT_SPEED) > highest(Climb::BOUND, MOVEMENT_SPEED / 2.0));

        let frame = common::body::frame("salamander").unwrap();
        let long = Climb::BOUND.by(Some(&frame), MOVEMENT_SPEED);
        for (wide, deep, strides) in [(1, 2, true), (1, 9, true), (2, 2, false), (2, 9, false), (3, 2, false)] {
            assert_eq!(crosses(long, wide, deep, 0), strides, "{wide} wide and {deep} deep");
        }
        let snake = Climb::BOUND.by(Some(&common::body::Frame { height: frame.height / 2.0, ..frame }), MOVEMENT_SPEED);
        assert!(!crosses(snake, 1, 2, 0) && crosses(snake, 1, 9, 0), "one half as high slinks through what is a tile wide, but not down a chasm");
        assert!(crosses(long, 1, 9, 1) && crosses(long, 1, 9, -1) && !crosses(long, 1, 9, 2), "to a walk from where it goes");
    }

    /// A long body told to strides over a chasm a tile wide at its pace, level
    /// but for where it is bound, and is on the ground again past it, however
    /// its time is sliced; ahead or backing.
    #[test]
    fn a_long_body_strides_over_a_chasm() {
        for (up, course) in [(0, Course::AHEAD), (1, Course::AHEAD), (-1, Course::AHEAD), (0, Course::BACK)] {
            let (map, input) = clinging(move |q| (match q { ..=0 => 0, 1 => -20, _ => up }, common::Cover::NONE), 0, 0.0);
            let heading = if course == Course::BACK { input.heading.reversed() } else { input.heading };
            let rises = (up as f32 * RISE / spacing() * 1000.0) as i16;
            let input = MovementInput { course: Some(course), heading, movement_speed: if course == Course::BACK { 0.004 / BACK_PACE } else { 0.004 }, airtime: Air::Striding { rises, over: false }, ..input };
            let mut last = stands(&input, &map);
            let end = carried_on(input, 1000, 5, &map, |at| {
                let now = stands(at, &map);
                assert!((now.1 - last.1).abs() < 0.35 && (now.0 - last.0 - 0.02).abs() < 1e-3, "{up} up it went from {last:?} to {now:?}");
                last = now;
            });
            assert_eq!((end.airtime, end.position.tile.q), (Air::Grounded, 2), "{up} up it came to {:?}", end.position);
            for slice in [1, 125] {
                let other = carried_on(input, 1000, slice, &map, |_| {});
                let (a, b) = (stands(&end, &map), stands(&other, &map));
                assert!((a.0 - b.0).abs() < 0.012 && (a.1 - b.1).abs() < 0.012 && other.airtime == end.airtime, "{up} up in slices of {slice}: {a:?}, {b:?}");
            }
        }
    }

    /// Down over a foe's head a long body comes as far as that and no
    /// further, and not from the foe's own level at all.
    #[test]
    fn a_long_body_hangs_over_a_foe() {
        for deep in [2, 3, 4] {
            let (map, input) = clinging(move |q| (if q >= 1 { -deep } else { 0 }, common::Cover::NONE), 0, 0.0);
            let foe = Qrz { q: 1, r: 0, z: 1 - deep };
            let end = carried_on(MovementInput { shut: Shut::of(foe, [foe]), ..input }, 3000, 25, &map, |at| assert!(at.airtime.grounded()));
            let over = stands(&end, &map).1 - (1 - deep) as f32 * RISE;
            assert!(end.position.tile.q == 1 && (over - HANGS).abs() < 0.05, "{deep} deep it hangs {over} over it");
        }
        let (map, input) = clinging(|_| (0, common::Cover::NONE), 0, 0.0);
        let foe = Qrz { q: 1, r: 0, z: 1 };
        let end = carried_on(MovementInput { shut: Shut::of(foe, [foe]), ..input }, 1000, 25, &map, |_| {});
        assert_eq!(end.position.tile.q, 0, "on its own level the foe is in its way");
    }

    /// Level ground with a bouncer in its middle that throws `levels` up,
    /// and a wall two tiles north of it, `wall` levels high.
    fn sprung(levels: u8, wall: i32) -> Map {
        let map = create_test_map();
        for q in -12..=12 {
            for r in -12..=12 {
                let cover = if (q, r) == (0, 0) { common::Cover::NONE.with_bouncer(levels) } else { common::Cover::NONE };
                map.insert(Qrz { q, r, z: if r <= -2 { wall } else { 0 } }, EntityType::Decorator(Decorator { cover, is_solid: false }));
            }
        }
        map
    }

    /// One that lets go of its keys as a bouncer throws it drifts to the middle of
    /// that, and is thrown again and again unhurt until it moves, however its
    /// time is sliced; it is not drawn back off a wall it was thrown up, nor onto
    /// a bouncer it only hops beside.
    #[test]
    fn a_player_that_holds_no_way_stays_on_its_bouncer() {
        let map = sprung(25, 20);
        let off = |input: &MovementInput| (map.convert(input.position.tile).xz() + input.position.offset.xz()).length();
        for (q, r) in [(0, 1), (1, 0), (-1, 1)] {
            let way = Heading::from_hex(Qrz { q: -q, r: -r, z: 0 });
            let onto = MovementInput { position: Position::at_tile(Qrz { q, r, z: 1 }), ..walking(way, true) };
            for held in [200, 300, 450] {
                let thrown = carried_on(onto, held, 5, &map, |_| {});
                assert!(thrown.airtime.thrown(), "{held} ms on it is {:?}", thrown.airtime);
                let mut ends = Vec::new();
                for slice in [5, 50, 125] {
                    let (mut input, mut throws, mut rose) = (MovementInput { course: None, ..thrown }, 0, true);
                    for _ in 0..12_000 / slice {
                        let out = advance(input, slice, &map);
                        assert_eq!(out.fell_ms, 0, "it came down off it, from {held} ms of running");
                        throws += (out.airtime.thrown() && !rose) as u32;
                        rose = out.airtime.thrown();
                        input = MovementInput { airtime: out.airtime, ..carried(input, &out) };
                    }
                    assert!(off(&input) < 0.01 && throws >= 3, "thrown {throws} times more it is {} off", off(&input));
                    ends.push((input.airtime, throws as i32));
                }
                let age = |air: &Air| if let Air::Falling(age) = air { *age as i32 } else { i32::MAX };
                // Each landing lies on a whole millisecond, and may round to either side
                assert!(ends.iter().all(|(end, throws)| (age(end) - age(&ends[0].0)).abs() <= throws + 1), "{ends:?}");
            }
        }
        // Over the wall it was thrown at, with the bouncer's own tile the next
        let wall = Map::new(qrz::Map::new(HEX_RADIUS, RISE));
        for (q, r) in (-4..=4).flat_map(|q| (-4..=4).map(move |r| (q, r))) {
            let cover = if (q, r) == (0, 0) { common::Cover::NONE.with_bouncer(25) } else { common::Cover::NONE };
            wall.insert(Qrz { q, r, z: if r < 0 { 20 } else { 0 } }, EntityType::Decorator(Decorator { cover, is_solid: false }));
        }
        let over = MovementInput { position: Position::at_tile(Qrz { q: 0, r: -1, z: 24 }), airtime: Air::Falling(-200), ..walking(Heading::NORTH, false) };
        let down = carried_on(over, 3000, 5, &wall, |_| {});
        assert_eq!((down.airtime, down.position.tile), (Air::Grounded, Qrz { q: 0, r: -1, z: 21 }));
        let hops = MovementInput { position: Position::at_tile(Qrz { q: 0, r: 1, z: 1 }), airtime: Air::Rising(JUMP_DURATION_MS), ..walking(Heading::NORTH, false) };
        let down = carried_on(hops, 2000, 5, &map, |_| {});
        assert_eq!((down.airtime, down.position.tile), (Air::Grounded, Qrz { q: 0, r: 1, z: 1 }));
    }

    /// A player that runs onto a bouncer goes up as many levels as it
    /// throws, and one held at a wall that much lower goes on over it. What
    /// goes through what stands walks over it.
    #[test]
    fn a_bouncer_throws_a_player_and_nothing_else() {
        for levels in [5, 20, common::throw::MOST] {
            let map = sprung(levels, levels as i32 - 2);
            let input = MovementInput { position: Position::at_tile(Qrz { q: 0, r: 1, z: 1 }), ..walking(Heading::NORTH, true) };
            let mut top = f32::MIN;
            let high = |input: &MovementInput| (input.position.tile.z - 1) as f32 * RISE + input.position.offset.y;
            let mut end = input;
            while end.position.tile.r > -6 {
                end = carried_on(end, 5, 5, &map, |input| top = top.max(high(input)));
            }
            let end = carried_on(MovementInput { course: None, ..end }, 6000, 5, &map, |_| {});
            assert!((top - levels as f32 * RISE).abs() < 0.05 * RISE, "thrown {levels} levels it goes up {}", top / RISE);
            assert_eq!((end.airtime, end.position.tile.z - 1), (Air::Grounded, levels as i32 - 2), "thrown {levels} levels it is not on the wall");
            let mut top = f32::MIN;
            let end = carried_on(MovementInput { collides: false, ..input }, 1000, 5, &map, |input| top = top.max(high(input)));
            assert!(top.abs() < 1e-3 && end.position.tile.r < 1, "what is no player is thrown up {top}");
        }
    }

    /// A throw is the same however it is sliced: come to on foot, at a
    /// slant, in a jump's crouch or down out of the air, and along a wall.
    #[test]
    fn a_throw_is_the_same_however_it_is_sliced() {
        for (wall, levels) in [(0, 9), (7, 9), (40, 9)] {
            let map = sprung(levels, wall);
            for slot in 0..crate::components::heading::HEADING_SLOTS {
                let way = Heading::from_slot(slot);
                let from = map.convert(Qrz::default()).xz() - way.to_world_dir() * 2.2 + way.to_world_dir().perp() * 0.4;
                for (air, y) in [(Air::Grounded, 0.0), (Air::Crouching { left: 100, pace: 40, rises: 250 }, 0.0), (Air::Falling(30), 1.3)] {
                    let input = MovementInput { position: Position::new(Qrz { q: 0, r: 0, z: 1 }, Vec3::new(from.x, y, from.y)), airtime: air, ..walking(way, true) };
                    let whole = calculate_movement(input, 2000, &map);
                    for slice in [1, 8, 125] {
                        let sliced = run(input, 2000, slice, &map);
                        let off = (whole.position.offset - sliced.position.offset).length();
                        assert!(off < 2e-2 && whole.airtime.same_kind(sliced.airtime), "{way:?} from {air:?} at a wall of {wall} in {slice} ms slices: {off} apart, {:?} and {:?}", whole.airtime, sliced.airtime);
                    }
                }
            }
        }
    }

    /// A bouncer throws a rider off its horse: it goes up and comes down as
    /// one afoot that was thrown from there, and comes to the same place
    /// however it is sliced, turning as it goes.
    #[test]
    fn a_bouncer_throws_a_rider_off_its_horse() {
        let map = sprung(9, 0);
        let person = MovementInput { turn: 1, ..walking(Heading::NORTH, true) };
        let rides = |input: MovementInput| MovementInput {
            pace: 2.0,
            turn_pace: 0.6,
            frame: common::body::frame("horse"),
            draft: 2.0,
            afoot: Some(Afoot { pace: input.pace, turn_pace: input.turn_pace, draft: input.draft }),
            ..input
        };
        let on = MovementInput { position: Position::at_tile(Qrz { q: 0, r: 0, z: 1 }), ..person };
        for slice in [1, 8, 125] {
            let [rode, walked] = [rides(on), on].map(|input| run(input, 2000, slice, &map));
            assert_eq!((rode.position, rode.airtime, rode.heading, rode.trunk), (walked.position, walked.airtime, walked.heading, walked.trunk), "thrown from where it stands, in {slice} ms slices");
        }
        for slot in 0..crate::components::heading::HEADING_SLOTS {
            let way = Heading::from_slot(slot);
            let from = map.convert(Qrz::default()).xz() - way.to_world_dir() * 2.2 + way.to_world_dir().perp() * 0.4;
            let input = rides(MovementInput { position: Position::new(Qrz { q: 0, r: 0, z: 1 }, Vec3::new(from.x, 0.0, from.y)), turn: 0, trunk: way.radians(), heading: way, ..person });
            let whole = calculate_movement(input, 750, &map);
            assert!(whole.airtime.thrown(), "{way:?} it comes onto the bouncer and goes up");
            let far = |ms: i16| calculate_movement(input, ms, &map).position.offset.xz();
            let gone = far(750).distance(far(650));
            assert!((gone - 100.0 * MOVEMENT_SPEED).abs() < 1e-3, "{way:?} it goes up at a walker's pace, {gone} in 100 ms");
            for slice in [1, 10, 125] {
                let sliced = run(input, 750, slice, &map);
                let off = (whole.position.offset - sliced.position.offset).length();
                assert!(off < 2e-2 && whole.airtime.same_kind(sliced.airtime), "{way:?} in {slice} ms slices: {off} apart, {:?} and {:?}", whole.airtime, sliced.airtime);
            }
        }
    }

    /// One a bouncer throws goes up past a roof it would be thrown into, held
    /// off it as off a wall, and never through it.
    #[test]
    fn a_throw_goes_through_no_roof() {
        let bare = EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: false });
        for top in 12..=30 {
            let map = sprung(20, 0);
            for (q, r) in (-12..=12).flat_map(|q| (-12..=-1).map(move |r| (q, r))) {
                map.insert(Qrz { q, r, z: top }, bare);
                map.insert_under(q, r, common::grid::Floor { ground: common::grid::Ground::level(0), roof: (top - 3).into(), water: None }, bare);
            }
            let input = MovementInput { position: Position::at_tile(Qrz { q: 0, r: 1, z: 1 }), ..walking(Heading::NORTH, true) };
            let mut last = 0.0;
            let mut end = input;
            let mut each = |input: &MovementInput| {
                let feet = (input.position.tile.z - 1) as f32 * RISE + input.position.offset.y;
                assert!((feet - last).abs() < 0.12 * 5.0, "under a roof with its top at {top} its feet leap from {last} to {feet}");
                last = feet;
            };
            while end.position.tile.r > -6 {
                end = carried_on(end, 5, 5, &map, &mut each);
            }
            let end = carried_on(MovementInput { course: None, ..end }, 6000, 5, &map, |_| {});
            let onto = if top <= 20 { top } else { 0 };
            assert_eq!(end.position.tile.z - 1, onto, "thrown 20 levels by a roof with its top at {top}");
        }
    }

    /// Every bouncer the world lays throws one who runs over it toward the
    /// flat it is laid for up onto that flat, or a ledge over it, over the
    /// ground as the world has it, and in the halls under their roofs.
    #[test]
    fn every_bouncer_the_world_lays_is_made() {
        let tiles = world::World::new(world::WORLD_SEED);
        let islands: Vec<_> = (0..=1).flat_map(|a| (-1..=1).map(move |b| (a, b))).filter_map(|cell| tiles.island(cell)).collect();
        let made = flown(&tiles, islands.iter().flat_map(|island| &island.bouncers));
        assert!(made > 0, "nothing is thrown");
    }

    /// Flies the throw of each of `bouncers` over the ground of `tiles` and says how
    /// many there were, each of which must come up.
    fn flown<'a>(tiles: &world::World, bouncers: impl Iterator<Item = &'a world::island::Bouncer>) -> usize {
        let (mut made, mut missed) = (0, Vec::new());
        for bouncer in bouncers {
            let map = create_test_map();
            for (q, r) in (-16..=16).flat_map(|dq| (-16..=16).map(move |dr| (bouncer.tile.0 + dq, bouncer.tile.1 + dr))) {
                let tile = tiles.tile(q, r);
                let at = Qrz { q, r, z: tile.ground.z };
                map.insert(at, EntityType::Decorator(Decorator { cover: tile.cover, is_solid: true }));
                map.set_water(at, tile.water);
                map.set_fine(at, tile.ground.fine);
                map.set_bends(q, r, tiles.bends(q, r));
                for (floor, cover) in tile.under {
                    map.insert_under(q, r, floor, EntityType::Decorator(Decorator { cover, is_solid: true }));
                }
            }
            let lands = bouncer.level + bouncer.levels as i32 - common::grid::JUMP as i32;
            // It aims past the edge it is thrown to, not at it.
            let past = (2 * bouncer.onto.0 - bouncer.tile.0, 2 * bouncer.onto.1 - bouncer.tile.1);
            let toward = |input: &MovementInput| {
                let (dq, dr) = (past.0 - input.position.tile.q, past.1 - input.position.tile.r);
                let to: Vec3 = map.convert(Qrz { q: dq, r: dr, z: 0 }) - input.position.offset;
                Heading::from_degrees(to.x.atan2(-to.z).to_degrees())
            };
            let feet = Qrz { q: bouncer.tile.0, r: bouncer.tile.1, z: bouncer.level + 1 };
            let mut input = MovementInput { position: Position::at_tile(feet), ..walking(Heading::NORTH, true) };
            let (mut ms, mut come) = (0, false);
            while ms < 125 || !input.airtime.grounded() {
                let over = input.position.reached(&map);
                come |= map.stood(Qrz { z: lands + 1, ..over }).is_some_and(|floor| floor.z + 1 >= lands);
                // It runs on over the top.
                if !come {
                    input.heading = toward(&input);
                }
                let out = advance(input, 125, &map);
                input = MovementInput { airtime: out.airtime, ..carried(input, &out) };
                ms += 125;
                assert!(ms < 20_000, "{bouncer:?} throws one who never comes down");
            }
            made += 1;
            let stands = map.stood(input.position.reached(&map)).map(|floor| floor.z);
            if stands.is_none_or(|stands| stands + 1 < lands) {
                missed.push(format!("{bouncer:?} to {lands} lets one down at {stands:?} on {:?} after {ms} ms", input.position.tile));
            }
        }
        assert!(missed.is_empty(), "{} of {made} throws miss:\n{}", missed.len(), missed.join("\n"));
        made
    }

    /// The ground about a crossing of the world as the server lays it, the deck of its bridge over
    /// it as far as the spans `laid` say.
    fn bridged(tiles: &world::World, crossing: &world::bridge::Crossing, laid: impl Fn(u8) -> bool) -> Map {
        let map = create_test_map();
        let ends = crossing.ends.map(|(x, y)| world::world_to_hex(x, y));
        let range = |of: fn((i32, i32)) -> i32| ends.map(of).into_iter().min().unwrap() - 8..=ends.map(of).into_iter().max().unwrap() + 8;
        for (q, r) in range(|at| at.0).flat_map(|q| range(|at| at.1).map(move |r| (q, r))) {
            let tile = tiles.tile(q, r);
            let at = Qrz { q, r, z: tile.ground.z };
            map.insert(at, EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: true }));
            map.set_water(at, tile.water);
            map.set_fine(at, tile.ground.fine);
            map.set_bends(q, r, tiles.bends(q, r));
            for (floor, _) in tile.under {
                map.insert_under(q, r, floor, EntityType::Decorator(default()));
            }
            if let Some(deck) = tiles.deck(q, r).filter(|deck| laid(deck.span)) {
                map.deck(Qrz { q, r, z: deck.ground.z }, deck.ground.fine, EntityType::Decorator(default()));
            }
        }
        map
    }

    /// A bridge is walked from the one landing to the other on foot and on its feet, on every
    /// bearing one runs; a wagon's way goes over it; and one that is not whole ends in the sea.
    #[test]
    fn a_bridge_is_walked_from_shore_to_shore() {
        let tiles = world::World::new(world::WORLD_SEED);
        let crossings: Vec<_> = tiles.crossings(0, 0).into_iter().take(5).collect();
        assert!(!crossings.is_empty());
        for crossing in crossings {
            let bridge = crate::bridge::Bridge::over(&crossing, &[]);
            let at = crate::bridge::Bridge::at(&crossing);
            let walk = |map: &Map, most: u32| {
                let start = Position { tile: at + Qrz::Z, offset: Vec3::new(bridge.ends[0].x, 0.0, bridge.ends[0].y) };
                let mut input = MovementInput { position: start, draft: 0.9, ..walking(Heading::NORTH, true) };
                let mut ms = 0;
                loop {
                    let stands = (map.convert(Qrz { z: 0, ..input.position.tile - at }) + input.position.offset).xz();
                    let left = bridge.ends[1] - stands;
                    if left.length() < 1.5 || ms > most {
                        return (input, left.length());
                    }
                    input.heading = Heading::from_world_dir(left).unwrap();
                    let out = advance(input, 125, map);
                    input = MovementInput { airtime: out.airtime, ..carried(input, &out) };
                    assert!(input.airtime.grounded() || most < 60_000, "off its feet {:.1} from the end of {crossing:?}", left.length());
                    ms += 125;
                }
            };
            let whole = bridged(&tiles, &crossing, |_| true);
            let (_, left) = walk(&whole, 60_000);
            assert!(left < 1.5, "stopped {left:.1} short of the end of {crossing:?}");

            let ends = crossing.ends.map(|(x, y)| world::world_to_hex(x, y)).map(|(q, r)| whole.stood(Qrz { q, r, z: at.z + 1 }).unwrap());
            let way = crate::path::find(&whole, ends[0], ends[1], 0).expect("a wagon goes over it");
            assert!(way.iter().any(|&tile| whole.decked(tile)) && way.iter().all(|tile| (tile.z - at.z).abs() <= 2), "{way:?}");

            let half = crossing.spans() / 2;
            let begun = bridged(&tiles, &crossing, |span| span != half);
            assert_eq!(crate::path::find(&begun, ends[0], ends[1], 0), None, "a way over a bridge with a span missing");
            let (fell, _) = walk(&begun, 40_000);
            let floor = begun.stood(fell.position.reached(&begun)).unwrap();
            assert!(!begun.decked(floor) && floor.z < at.z, "stands on {floor:?} past the end of a bridge at {}", at.z);
        }
    }

    /// A swimmer goes on under a deck that nothing is close beneath, at the water's height.
    #[test]
    fn a_swimmer_goes_under_a_bridge() {
        for high in [2, 4, 9] {
            let map = create_test_map();
            let bare = EntityType::Decorator(Decorator { cover: common::Cover::NONE, is_solid: true });
            for (q, r) in (-3..=3).flat_map(|q| (-14..=3).map(move |r| (q, r))) {
                map.insert(Qrz { q, r, z: -11 }, bare);
                map.set_water(Qrz { q, r, z: -11 }, Some(0));
                if (-8..=-6).contains(&r) {
                    map.deck(Qrz { q, r, z: high }, 0, bare);
                }
            }
            let draft = 0.9;
            let afloat = support_y_from(Qrz { q: 0, r: 0, z: 0 }, Vec2::ZERO, Qrz { q: 0, r: 0, z: -11 }, draft, &map);
            let start = Position { tile: Qrz { q: 0, r: 0, z: 0 }, offset: Vec3::new(0.0, afloat, 0.0) };
            let mut input = MovementInput { position: start, draft, ..walking(Heading::NORTH, true) };
            for _ in 0..200 {
                let out = advance(input, 125, &map);
                input = MovementInput { airtime: out.airtime, ..carried(input, &out) };
                let feet = input.position.tile.z as f32 * RISE + input.position.offset.y;
                assert!((feet - afloat).abs() < 0.05, "under a deck at {high} its feet go from {afloat} to {feet} on {:?}", input.position.tile);
                if input.position.tile.r <= -11 {
                    break;
                }
            }
            assert!(input.position.tile.r <= -11, "a deck at {high} held it at {:?}", input.position.tile);
        }
    }

    /// A player runs further in a throw than the world lays bouncers by.
    #[test]
    fn a_player_runs_as_far_as_a_bouncer_is_laid_by() {
        assert!(world::island::CARRIED < MOVEMENT_SPEED as f64 / (common::grid::HEX_RADIUS as f64 * 3f64.sqrt()));
    }
}
